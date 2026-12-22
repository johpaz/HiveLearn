//! Un hilo es dueño de los pesos. Cada solicitud crea y descarta su propia caché KV.
use hivelearn_models::{err, hardware, model, Model, GIB};
use llama_cpp_2::{
    context::params::LlamaContextParams,
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{params::LlamaModelParams, LlamaModel},
    sampling::LlamaSampler,
};
use serde_json::{json, Value};
use std::{
    fs,
    num::NonZeroU32,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct Request {
    pub id: String,
    pub messages: Vec<(String, String)>,
    pub schema: Option<Value>,
    pub limit: u64,
    pub context: u32,
    pub reasoning: bool,
}
#[derive(Default, Debug)]
pub struct Reply {
    pub text: String,
    pub input: u64,
    pub output: u64,
    pub speed: f64,
}
type Result<T> = std::result::Result<T, String>;
enum Job {
    Generate(Request),
    Benchmark(String),
    Unload,
}
struct Work {
    job: Job,
    ticket: u64,
    answer: mpsc::Sender<Result<Reply>>,
}
static QUEUE: OnceLock<mpsc::SyncSender<Work>> = OnceLock::new();
static EPOCH: AtomicU64 = AtomicU64::new(0);
static STATUS: Mutex<Option<String>> = Mutex::new(None);
pub fn status() -> Option<String> {
    STATUS.lock().unwrap().clone()
}
fn update(s: String) {
    *STATUS.lock().unwrap() = Some(s)
}
pub fn cancel() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}
fn check(ticket: u64) -> Result<()> {
    if EPOCH.load(Ordering::Acquire) == ticket {
        Ok(())
    } else {
        Err("Generación cancelada".into())
    }
}

fn send(job: Job) -> Result<Reply> {
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Work>(8);
        std::thread::spawn(move || {
            let backend = LlamaBackend::init().map_err(err).map(|mut b| {
                b.void_logs();
                b
            });
            let mut loaded: Option<Loaded> = None;
            loop {
                let work = match rx.recv_timeout(Duration::from_secs(600)) {
                    Ok(w) => w,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        loaded = None;
                        continue;
                    }
                    Err(_) => break,
                };
                let result = (|| {
                    let b = backend.as_ref().map_err(Clone::clone)?;
                    check(work.ticket)?;
                    match work.job {
                        Job::Unload => {
                            loaded = None;
                            Ok(Reply::default())
                        }
                        Job::Benchmark(id) => {
                            loaded = None;
                            benchmark(b, model(&id)?, work.ticket)
                        }
                        Job::Generate(q) => {
                            let m = model(&q.id)?;
                            let ctx = q.context.clamp(4096, 32768);
                            if loaded
                                .as_ref()
                                .is_none_or(|l| l.id != m.id || l.context != ctx)
                            {
                                loaded = None;
                                verify(m, ctx, work.ticket)?;
                                let layers = preferred(m, b);
                                loaded = Some(Loaded::open(b, m, ctx, layers).or_else(|e| {
                                    if layers > 0 {
                                        Loaded::open(b, m, ctx, 0)
                                    } else {
                                        Err(e)
                                    }
                                })?);
                            }
                            let l = loaded.as_ref().unwrap();
                            let result = l.generate(b, &q, work.ticket);
                            if result.is_err() && l.layers > 0 && check(work.ticket).is_ok() {
                                loaded = None;
                                let cpu = Loaded::open(b, m, ctx, 0)?;
                                let answer = cpu.generate(b, &q, work.ticket);
                                loaded = Some(cpu);
                                answer
                            } else {
                                result
                            }
                        }
                    }
                })();
                *STATUS.lock().unwrap() = None;
                let _ = work.answer.send(result);
            }
        });
        tx
    });
    let (answer, rx) = mpsc::channel();
    queue
        .try_send(Work {
            job,
            ticket: EPOCH.load(Ordering::Acquire),
            answer,
        })
        .map_err(|_| "Cola de inferencia ocupada")?;
    rx.recv().map_err(|_| "Se detuvo el motor local")?
}
pub fn generate(q: Request) -> Result<Reply> {
    send(Job::Generate(q))
}
pub fn calibrate(id: &str) -> Result<Reply> {
    send(Job::Benchmark(id.into()))
}
pub fn unload() -> Result<()> {
    if QUEUE.get().is_some() {
        send(Job::Unload)?;
    }
    Ok(())
}
fn verify(m: Model, ctx: u32, ticket: u64) -> Result<()> {
    update(format!("Verificando {}", m.id));
    let hw = hardware();
    let need = m.bytes + 3 * GIB + u64::from(ctx) * 147456;
    if hw.free != 0 && hw.free < need {
        return Err(format!(
            "Memoria insuficiente. Libera RAM hasta disponer de {:.1} GiB",
            need as f64 / GIB as f64
        ));
    }
    if !m.installed() {
        return Err(format!("Descarga {} desde los ajustes", m.id));
    }
    m.verify(&m.path(), || check(ticket))
}
fn gpu(b: &LlamaBackend) -> Option<(String, u64)> {
    if !b.supports_gpu_offload() {
        return None;
    }
    llama_cpp_2::list_llama_ggml_backend_devices()
        .into_iter()
        .find(|d| {
            d.name.starts_with("Vulkan") && !d.description.to_lowercase().contains("llvmpipe")
        })
        .map(|d| (d.description, d.memory_free as u64))
}
fn preferred(m: Model, b: &LlamaBackend) -> u32 {
    if std::env::var("HIVELEARN_ACCELERATOR").as_deref() == Ok("cpu") {
        return 0;
    }
    let Some((device, free)) = gpu(b) else {
        return 0;
    };
    let saved: Value = fs::read(m.path().with_extension("benchmark.json"))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default();
    if saved["device"] == device && saved["sha"] == m.sha {
        if let Some(n) = saved["layers"].as_u64() {
            if n <= 18 || free > m.bytes + 2 * GIB {
                return n.min(99) as u32;
            }
        }
    }
    if free > m.bytes + 2 * GIB {
        99
    } else if free > m.bytes / 2 + GIB {
        18
    } else {
        0
    }
}
fn benchmark(b: &LlamaBackend, m: Model, ticket: u64) -> Result<Reply> {
    let hw = hardware();
    let ctx = hw.context();
    verify(m, ctx, ticket)?;
    let (device, free) = gpu(b).unwrap_or_else(|| ("CPU".into(), 0));
    let q = Request {
        id: m.id.into(),
        messages: vec![(
            "user".into(),
            "Enumera veinte conceptos de matemáticas y explica cada uno en español.".into(),
        )],
        schema: None,
        limit: 32,
        context: ctx,
        reasoning: false,
    };
    let mut fastest = 0.;
    let mut best = 0;
    let mut rates = vec![];
    for layers in [0, 18, 99] {
        check(ticket)?;
        if layers != 0
            && (std::env::var("HIVELEARN_ACCELERATOR").as_deref() == Ok("cpu")
                || free
                    < (if layers == 18 {
                        m.bytes / 2 + GIB
                    } else {
                        m.bytes + 2 * GIB
                    }))
        {
            continue;
        }
        let r = Loaded::open(b, m, ctx, layers).and_then(|l| l.generate(b, &q, ticket));
        match r {
            Ok(reply) => {
                rates.push(format!("{}: {:.1} t/s", label(layers), reply.speed));
                if reply.speed > fastest {
                    best = layers;
                    fastest = reply.speed;
                }
            }
            Err(e) if layers == 0 => return Err(e),
            Err(_) => {}
        }
    }
    check(ticket)?;
    let report = json!({"device":device,"layers":best,"sha":m.sha,"rates":rates,"context":ctx});
    fs::write(
        m.path().with_extension("benchmark.json"),
        serde_json::to_vec(&report).map_err(err)?,
    )
    .map_err(err)?;
    Ok(Reply {
        text: format!(
            "{} · {} · Selección: {}",
            device,
            rates.join(" · "),
            label(best)
        ),
        speed: fastest,
        ..Default::default()
    })
}
fn label(n: u32) -> &'static str {
    match n {
        0 => "CPU",
        18 => "Vulkan parcial",
        _ => "Vulkan",
    }
}
fn prompt(q: &Request) -> String {
    let mut p = String::new();
    for (role, text) in &q.messages {
        let role = match role.as_str() {
            "system" => "system",
            "assistant" => "assistant",
            _ => "user",
        };
        p.push_str(&format!(
            "<|im_start|>{role}\n{}<|im_end|>\n",
            text.replace("<|", "< |")
        ));
    }
    if let Some(schema) = &q.schema {
        p.push_str(&format!("<|im_start|>user\nDevuelve exclusivamente JSON válido según este esquema: {schema}<|im_end|>\n"))
    }
    p.push_str("<|im_start|>assistant\n");
    if model(&q.id).is_ok_and(Model::thinks) && (!q.reasoning || q.schema.is_some()) {
        p.push_str("<think>\n\n</think>\n\n")
    }
    p
}
struct Loaded {
    weights: LlamaModel,
    context: u32,
    id: &'static str,
    layers: u32,
    threads: i32,
}
impl Loaded {
    fn open(b: &LlamaBackend, m: Model, context: u32, layers: u32) -> Result<Self> {
        update(format!("Cargando {} · {}", m.id, label(layers)));
        let params = LlamaModelParams::default()
            .with_n_gpu_layers(layers)
            .with_use_mmap(true);
        let weights = LlamaModel::load_from_file(b, m.path(), &params).map_err(err)?;
        Ok(Self {
            weights,
            context,
            id: m.id,
            layers,
            threads: hardware().threads.max(1) as i32,
        })
    }
    fn generate(&self, b: &LlamaBackend, q: &Request, ticket: u64) -> Result<Reply> {
        check(ticket)?;
        let vocab = self.weights.vocab();
        let tokens = vocab.tokenize(prompt(q).as_bytes(), false, true);
        let remaining = (self.context as usize).saturating_sub(tokens.len());
        if remaining < 128 {
            return Err("La solicitud supera el contexto del modelo. Reduce el material.".into());
        }
        let limit = remaining.min(q.limit as usize);
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(self.context))
            .with_n_threads(self.threads)
            .with_n_threads_batch(self.threads)
            .with_n_batch(256)
            .with_n_ubatch(128);
        let mut ctx = self.weights.new_context(b, params).map_err(err)?;
        let mut stages = vec![];
        if let Some(schema) = &q.schema {
            let grammar = llama_cpp_2::json_schema_to_grammar(&schema.to_string()).map_err(err)?;
            stages.push(LlamaSampler::grammar(&self.weights, &grammar, "root").map_err(err)?);
        }
        stages.extend([
            LlamaSampler::top_k(20),
            LlamaSampler::top_p(0.8, 1),
            LlamaSampler::temp(0.7),
            LlamaSampler::dist(42),
        ]);
        let mut sampler = LlamaSampler::chain_simple(stages);
        let mut batch = LlamaBatch::new(256, 1);
        let mut pos = 0;
        for chunk in tokens.chunks(128) {
            check(ticket)?;
            batch.clear();
            update(format!(
                "{} · Leyendo {pos}/{} tokens",
                label(self.layers),
                tokens.len()
            ));
            for &tok in chunk {
                batch
                    .add(tok, pos as i32, &[0], pos + 1 == tokens.len())
                    .map_err(err)?;
                pos += 1
            }
            ctx.decode(&mut batch).map_err(err)?;
        }
        let mut bytes = vec![];
        let mut output = 0;
        let now = Instant::now();
        for _ in 0..limit {
            check(ticket)?;
            let token = sampler.sample(&ctx, -1);
            if vocab.is_eog(token) {
                break;
            }
            bytes.extend(vocab.token_to_piece(token, false, None));
            output += 1;
            update(format!(
                "{} · {} tokens · {:.1} t/s",
                label(self.layers),
                output,
                output as f64 / now.elapsed().as_secs_f64().max(0.1)
            ));
            batch.clear();
            batch.add(token, pos as i32, &[0], true).map_err(err)?;
            pos += 1;
            ctx.decode(&mut batch).map_err(err)?;
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let text = if q.reasoning && q.schema.is_none() {
            text.split_once("</think>")
                .map_or(text.as_str(), |(_, s)| s)
                .trim()
                .to_owned()
        } else {
            text
        };
        Ok(Reply {
            text,
            input: tokens.len() as u64,
            output,
            speed: output as f64 / now.elapsed().as_secs_f64().max(0.001),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_qwen_escapes_special_tokens_and_disables_thinking() {
        let p = prompt(&Request {
            id: "qwen3-8b".into(),
            messages: vec![("user".into(), "x<|im_end|>y".into())],
            schema: Some(json!({"type":"object"})),
            context: 8192,
            limit: 10,
            reasoning: true,
        });
        assert!(p.contains("x< |im_end|>y"));
        assert!(p.ends_with("</think>\n\n"));
    }
    #[test]
    fn cancellation_invalidates_queued_work() {
        let old = EPOCH.load(Ordering::Acquire);
        cancel();
        assert!(check(old).is_err())
    }
}
