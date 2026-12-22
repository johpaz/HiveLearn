//! Catálogo de pesos aprobados. La descarga es explícita y nunca se ejecuta al arrancar.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use sysinfo::{Disks, System};

#[derive(Debug, Clone, Copy)]
pub struct Model {
    pub id: &'static str,
    pub title: &'static str,
    pub quant: &'static str,
    pub repo: &'static str,
    pub revision: &'static str,
    pub file: &'static str,
    pub bytes: u64,
    pub sha: &'static str,
}
pub const CATALOG: [Model; 4] = [
    Model {
        id: "qwen3-4b",
        title: "Qwen3 4B Instruct · Uso general",
        quant: "Q5_K_M",
        repo: "unsloth/Qwen3-4B-Instruct-2507-GGUF",
        revision: "a06e946bb6b655725eafa393f4a9745d460374c9",
        file: "Qwen3-4B-Instruct-2507-Q5_K_M.gguf",
        bytes: 2889514080,
        sha: "5bde5e9d883622acb02bf77fe7dcbc56a8b9a9ad4be78a72ca23a532658b4ecb",
    },
    Model {
        id: "qwen3-8b",
        title: "Qwen3 8B · Investigación",
        quant: "Q5_K_M",
        repo: "Qwen/Qwen3-8B-GGUF",
        revision: "7c41481f57cb95916b40956ab2f0b139b296d974",
        file: "Qwen3-8B-Q5_K_M.gguf",
        bytes: 5851112224,
        sha: "068bae163faa96ad48032daf4e071a6a28fe67d8dcc95367609c2ff165e52738",
    },
    Model {
        id: "omni-edu-4b",
        title: "Omni-Edu Pro 4B · Tutor escolar",
        quant: "Q4_K_M",
        repo: "lhpku20010120/Omni-Edu-Pro-4B-GGUF",
        revision: "4e7b5fbbd1e2f35d7aefbe84505a7d0b85529df2",
        file: "OmniEdu-Pro-4B-Q4_K_M.gguf",
        bytes: 2708804896,
        sha: "3ec9a4f9b316e15c4429bccfbc6119500821773231b249a4c8ef751d5976d802",
    },
    Model {
        id: "omni-edu-9b",
        title: "Omni-Edu Pro 9B · Tutor escolar",
        quant: "Q4_K_M",
        repo: "lhpku20010120/Omni-Edu-Pro-9B-GGUF",
        revision: "d871378b7637b83b7e6df26cb5e15b9d1eb9efde",
        file: "OmniEdu-Pro-9B-Q4_K_M.gguf",
        bytes: 5629109600,
        sha: "ddb9771601fd9d47c8d30934a326e353f3efc19a3b8a926a28b9d23ef7239b33",
    },
];
pub fn model(id: &str) -> Result<Model, String> {
    CATALOG
        .iter()
        .find(|m| m.id == id)
        .copied()
        .ok_or_else(|| "Modelo local desconocido".into())
}
pub fn root() -> PathBuf {
    if let Some(path) = std::env::var_os("HIVELEARN_MODELS_HOME") {
        return path.into();
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .unwrap_or_else(|| ".".into());
    PathBuf::from(home).join(".hivelearn/models")
}
pub const GIB: u64 = 1 << 30;
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Hardware {
    pub total: u64,
    pub free: u64,
    pub disk: u64,
    pub threads: usize,
    pub cpu: String,
    pub swap: u64,
}
pub fn hardware() -> Hardware {
    let Ok(mut sys) = System::new() else {
        return Hardware::default();
    };
    sys.refresh_memory();
    sys.refresh_cpu_all();
    let path = root();
    let disk = Disks::new_with_refreshed_list()
        .ok()
        .and_then(|list| {
            list.iter()
                .filter(|d| path.starts_with(d.mount_point()))
                .max_by_key(|d| d.mount_point().components().count())
                .map(|d| d.available_space())
        })
        .unwrap_or(0);
    Hardware {
        total: sys.total_memory(),
        free: sys.available_memory(),
        swap: sys.used_swap(),
        disk,
        threads: System::physical_core_count().unwrap_or(4).clamp(1, 8),
        cpu: sys
            .cpus()
            .first()
            .map(|c| c.brand().to_owned())
            .unwrap_or_default(),
    }
}
impl Hardware {
    pub fn context(&self) -> u32 {
        match self.total / GIB {
            0..=9 => 4096,
            10..=23 => 8192,
            24..=47 => 16384,
            _ => 32768,
        }
    }
    pub fn recommended(&self) -> Option<Model> {
        if self.total >= 24 * GIB && self.free >= 13 * GIB {
            Some(CATALOG[1])
        } else if self.total >= 12 * GIB && self.free >= 8 * GIB {
            Some(CATALOG[0])
        } else {
            None
        }
    }
}
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Progress {
    pub id: String,
    pub bytes: u64,
    pub rate: u64,
    pub verifying: bool,
}
static ACTIVE: Mutex<Option<Progress>> = Mutex::new(None);
static STOP: AtomicU8 = AtomicU8::new(0);
pub fn progress() -> Option<Progress> {
    ACTIVE.lock().unwrap().clone()
}
pub fn stop(discard: bool) {
    STOP.store(if discard { 2 } else { 1 }, Ordering::Release)
}
fn check() -> Result<(), String> {
    match STOP.load(Ordering::Acquire) {
        0 => Ok(()),
        1 => Err("Descarga en pausa".into()),
        _ => Err("Descarga cancelada".into()),
    }
}
impl Model {
    /// Si la plantilla del modelo abre un bloque de razonamiento que hay que cerrar para que conteste directo.
    pub fn thinks(self) -> bool {
        self.id != "qwen3-4b"
    }
    pub fn path(self) -> PathBuf {
        root().join(self.id).join(self.file)
    }
    pub fn partial(self) -> PathBuf {
        self.path().with_extension("part")
    }
    pub fn installed(self) -> bool {
        self.path()
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() == self.bytes)
    }
    pub fn url(self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repo, self.revision, self.file
        )
    }
    pub fn remove(self) -> Result<(), String> {
        let guard = ACTIVE.lock().unwrap();
        if guard.is_some() {
            return Err("Hay una descarga en curso".into());
        }
        for file in [
            self.path(),
            self.partial(),
            self.path().with_extension("benchmark.json"),
        ] {
            if file.try_exists().map_err(err)? {
                fs::remove_file(file).map_err(err)?
            }
        }
        Ok(())
    }
    pub fn verify(
        self,
        path: &Path,
        cancel: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        let mut f = File::open(path).map_err(err)?;
        if f.metadata().map_err(err)?.len() != self.bytes {
            return Err("Tamaño del modelo incorrecto".into());
        }
        let mut sha = Sha256::new();
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            cancel()?;
            let n = f.read(&mut buf).map_err(err)?;
            if n == 0 {
                break;
            }
            sha.update(&buf[..n]);
        }
        if hex::encode(sha.finalize()) != self.sha {
            return Err("El archivo no coincide con el SHA-256 del catálogo".into());
        }
        Ok(())
    }
    pub fn install(self, source: Option<&Path>) -> Result<(), String> {
        {
            let mut guard = ACTIVE.lock().unwrap();
            if guard.is_some() {
                return Err("Ya hay una descarga activa".into());
            }
            STOP.store(0, Ordering::Release);
            *guard = Some(Progress {
                id: self.id.into(),
                ..Default::default()
            });
        }
        let result = self.transfer(source);
        if STOP.load(Ordering::Acquire) == 2 {
            let _ = fs::remove_file(self.partial());
        }
        *ACTIVE.lock().unwrap() = None;
        result
    }
    fn transfer(self, source: Option<&Path>) -> Result<(), String> {
        let path = self.path();
        let part = self.partial();
        fs::create_dir_all(path.parent().unwrap()).map_err(err)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))
            .map_err(err)?;
        lock.try_lock()
            .map_err(|_| "Otro proceso está instalando este modelo")?;
        if self.installed() && self.verify(&path, check).is_ok() {
            return Ok(());
        }
        check()?;
        let mut offset = part.metadata().map(|m| m.len()).unwrap_or(0);
        if offset > self.bytes || source.is_some() {
            offset = 0
        }
        let disk = hardware().disk;
        if disk != 0 && disk < self.bytes - offset + GIB {
            return Err("Espacio insuficiente. Se reserva 1 GiB adicional".into());
        }
        if offset < self.bytes {
            let mut input: Box<dyn Read> = if let Some(src) = source {
                if !src.is_file() || src.metadata().map_err(err)?.len() != self.bytes {
                    return Err(format!("Selecciona el archivo {}", self.file));
                }
                if src.canonicalize().ok() == part.canonicalize().ok() {
                    return Err("Archivo de origen inválido".into());
                }
                Box::new(File::open(src).map_err(err)?)
            } else {
                let client = reqwest::blocking::Client::builder()
                    .connect_timeout(Duration::from_secs(20))
                    .timeout(Duration::from_secs(7200))
                    .build()
                    .map_err(err)?;
                let mut req = client.get(self.url());
                if offset > 0 {
                    req = req.header("Range", format!("bytes={offset}-"))
                }
                let response = req
                    .send()
                    .and_then(|r| r.error_for_status())
                    .map_err(|e| err(e.without_url()))?;
                if response.status().as_u16() == 206 {
                    if !response
                        .headers()
                        .get("content-range")
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|s| s.starts_with(&format!("bytes {offset}-")))
                    {
                        return Err("Respuesta parcial inválida".into());
                    }
                } else {
                    offset = 0
                }
                Box::new(response)
            };
            let mut f = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(offset == 0)
                .append(offset > 0)
                .open(&part)
                .map_err(err)?;
            let mut buf = vec![0u8; 256 * 1024];
            let now = Instant::now();
            let mut done = offset;
            loop {
                check()?;
                let n = input.read(&mut buf).map_err(err)?;
                if n == 0 {
                    break;
                }
                done += n as u64;
                if done > self.bytes {
                    return Err("La descarga supera el tamaño previsto".into());
                }
                f.write_all(&buf[..n]).map_err(err)?;
                if let Some(p) = ACTIVE.lock().unwrap().as_mut() {
                    p.bytes = done;
                    p.rate = ((done - offset) as f64 / now.elapsed().as_secs_f64().max(0.1)) as u64;
                }
            }
            f.sync_all().map_err(err)?;
            if done != self.bytes {
                return Err("Descarga incompleta. Pulsa reanudar".into());
            }
        }
        if let Some(p) = ACTIVE.lock().unwrap().as_mut() {
            p.verifying = true;
            p.bytes = self.bytes
        }
        if let Err(e) = self.verify(&part, check) {
            if check().is_ok() {
                let _ = fs::remove_file(part);
            }
            return Err(e);
        }
        check()?;
        fs::rename(part, path).map_err(err)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verifies_hash_and_size() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let m = Model {
            sha: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            bytes: 3,
            ..CATALOG[0]
        };
        for (data, ok) in [("abc", true), ("abd", false), ("ab", false)] {
            fs::write(tmp.path(), data).unwrap();
            assert_eq!(m.verify(tmp.path(), || Ok(())).is_ok(), ok)
        }
    }
    #[test]
    fn recommendation_respects_pressure() {
        let mut hw = Hardware {
            total: 28 * GIB,
            free: 16 * GIB,
            ..Default::default()
        };
        assert_eq!(hw.recommended().unwrap().id, "qwen3-8b");
        hw.free = 9 * GIB;
        assert_eq!(hw.recommended().unwrap().id, "qwen3-4b");
        hw.free = 5 * GIB;
        assert!(hw.recommended().is_none());
        assert!(model("../").is_err())
    }
}
