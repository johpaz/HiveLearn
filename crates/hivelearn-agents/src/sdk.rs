//! El modelo real, a través del SDK de agentes en Rust (`hive-agent-core`): su máquina de estados lleva el
//! turno (presupuesto de salida, validación del esquema) y sus transportes nativos hablan con el proveedor.

use crate::config::Provider;
use crate::engine::llm::Llm;
use hive_agent_core::provider::{ModelEvent, NativeProvider};
use hive_agent_core::{Action, Engine, LoopPolicy, StopReason, StructuredOutput};
use serde_json::{json, Value};
use std::sync::{OnceLock, RwLock};

fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("no se pudo iniciar el runtime de red")
    })
}

/// Modelo configurable en caliente: la pantalla de ajustes cambia el proveedor sin reiniciar.
#[derive(Default)]
pub struct SdkLlm {
    provider: RwLock<Provider>,
}

impl SdkLlm {
    pub fn new(provider: Provider) -> SdkLlm {
        SdkLlm {
            provider: RwLock::new(provider),
        }
    }
    pub fn is_local(&self) -> bool {
        self.provider.read().unwrap().is_local()
    }
    pub fn set(&self, provider: Provider) {
        let old = std::mem::replace(&mut *self.provider.write().unwrap(), provider.clone());
        if old.is_local() && old.model != provider.model {
            let _ = hivelearn_inference::unload();
        }
    }
}

/// Configuración del transporte para el SDK.
fn transport(p: &Provider) -> Value {
    let mut config = json!({ "kind": p.kind, "base_url": p.base_url.trim_end_matches('/'), "timeout_ms": 180_000 });
    // Anthropic se autentica con la cabecera x-api-key (va en `headers`), no como token Bearer.
    if !p.api_key.trim().is_empty() && p.kind != "anthropic" {
        config["api_key"] = json!(p.api_key.trim());
    }
    if p.kind == "hiveagents" {
        config["context_window"] = json!(p.context_window.unwrap_or(50_000));
    }
    if p.kind == "openai_compatible" {
        // OpenAI pide `max_completion_tokens`; el resto de servidores compatibles, `max_tokens`.
        config["output_token_parameter"] = json!(if p.base_url.contains("api.openai.com") {
            "max_completion_tokens"
        } else {
            "max_tokens"
        });
    }
    config
}

fn explain(error: hive_agent_core::Error) -> String {
    let text = error.to_string();
    if text.starts_with("TIMEOUT") || text.starts_with("DEADLINE") {
        "El modelo tardó demasiado en responder.".into()
    } else if text.starts_with("PROVIDER_ERROR") {
        format!(
            "El proveedor de modelos rechazó la petición: {}",
            text.trim_start_matches("PROVIDER_ERROR: ")
                .chars()
                .take(300)
                .collect::<String>()
        )
    } else {
        format!(
            "Error del modelo: {}",
            text.chars().take(300).collect::<String>()
        )
    }
}

impl Llm for SdkLlm {
    fn complete(
        &self,
        system: &str,
        prompt: &str,
        schema_name: &str,
        schema: &Value,
        max_output_tokens: u64,
    ) -> Result<String, String> {
        let mut p = self.provider.read().unwrap().clone();
        if let Some(i) = ["programa_v1", "nivel_v1", "explicacion_v1"]
            .iter()
            .position(|s| *s == schema_name)
        {
            let model = p.agent_models[i].trim();
            if !model.is_empty() {
                p.model = model.to_string();
            }
        }
        if let Some(missing) = p.missing() {
            return Err(format!("Falta configurar el modelo. {missing}"));
        }
        let mut headers = p.headers.clone();
        if p.kind == "anthropic" && !p.api_key.trim().is_empty() {
            headers.insert("x-api-key".into(), p.api_key.trim().into());
        }
        let provider = if p.is_local() {
            None
        } else {
            Some(
                NativeProvider::from_json(&transport(&p).to_string())
                    .and_then(|n| n.with_headers(headers))
                    .map_err(explain)?,
            )
        };
        let mut policy = LoopPolicy {
            max_output_tokens: Some(max_output_tokens),
            ..Default::default()
        };
        let mut task = prompt.to_string();
        if p.structured {
            policy.structured_output = Some(StructuredOutput {
                name: schema_name.into(),
                schema: schema.clone(),
            });
        } else {
            // Sin soporte de esquema en el proveedor: el contrato va en el texto y se valida al recibirlo.
            task.push_str(&format!("\n\nResponde SOLO con un objeto JSON que cumpla este esquema (sin texto antes ni después):\n{schema}"));
        }
        let mut engine = Engine::with_policy(
            p.model.trim().to_string(),
            Some(system.to_string()),
            vec![],
            2,
            policy,
        )
        .map_err(explain)?;
        engine.start(task).map_err(explain)?;
        runtime().block_on(async {
            loop {
                match engine.action().clone() {
                    Action::Model { request } => {
                        if provider.is_none(){
                            let result=hivelearn_inference::generate(hivelearn_inference::Request{
                                id:p.model.clone(),messages:request.messages.into_iter().map(|m|(m.role,m.content.unwrap_or_default())).collect(),
                                schema:Some(schema.clone()),limit:request.max_output_tokens.unwrap_or(max_output_tokens),
                                context:p.context_window.unwrap_or(16384).clamp(4096,32768) as u32,reasoning:false,
                            })?;
                            engine.accept_reply(hive_agent_core::ModelReply{provider_state:None,content:Some(result.text),tool_calls:vec![],usage:Some(hive_agent_core::Usage{input_tokens:result.input,output_tokens:result.output})}).map_err(explain)?;
                            continue;
                        }
                        let stream = provider.as_ref().unwrap().start(request, false);
                        let reply = loop {
                            match stream.next().await.map_err(explain)? {
                                Some(ModelEvent::Reply { reply }) => break reply,
                                Some(_) => continue,
                                None => return Err("El modelo cerró la conexión sin responder.".to_string()),
                            }
                        };
                        engine.accept_reply(reply).map_err(explain)?;
                    }
                    Action::Complete { content, .. } => return Ok(content),
                    Action::Stopped { reason, .. } => {
                        return Err(match reason {
                            StopReason::InvalidStructuredOutput => "El modelo no respetó el formato pedido. Prueba otro modelo o desactiva la salida con esquema.".to_string(),
                            StopReason::OutputLimit => "La respuesta del modelo se cortó por el límite de salida.".to_string(),
                            other => format!("El modelo se detuvo: {other:?}"),
                        })
                    }
                    other => return Err(format!("El modelo pidió algo que la app no ofrece: {other:?}").chars().take(200).collect()),
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::serve;

    fn provider(port: u16, structured: bool) -> Provider {
        Provider {
            kind: "openai_compatible".into(),
            base_url: format!("http://127.0.0.1:{port}/v1"),
            model: "modelo-de-prueba".into(),
            api_key: "clave".into(),
            structured,
            ..Default::default()
        }
    }

    fn chat(content: &str) -> String {
        json!({ "id": "x", "object": "chat.completion", "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }], "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 } }).to_string()
    }

    fn schema() -> Value {
        json!({ "type": "object", "additionalProperties": false, "required": ["answer"], "properties": { "answer": { "type": "string" } } })
    }

    #[test]
    fn a_turn_goes_through_the_sdk_with_the_schema_the_key_and_the_budget() {
        let fake = serve(vec![(200, chat(r#"{"answer":"hola"}"#))]);
        let llm = SdkLlm::new(provider(fake.port, true));
        assert_eq!(
            llm.complete("Eres un tutor.", "Saluda", "saludo_v1", &schema(), 321)
                .unwrap(),
            r#"{"answer":"hola"}"#
        );
        let request = fake.seen.lock().unwrap()[0].clone();
        assert!(
            request.starts_with("POST /v1/chat/completions "),
            "{request}"
        );
        assert!(request
            .to_lowercase()
            .contains("authorization: bearer clave"));
        for expected in [
            r#""model":"modelo-de-prueba""#,
            "Eres un tutor.",
            "Saluda",
            "json_schema",
            "saludo_v1",
            r#""max_tokens":321"#,
        ] {
            assert!(request.contains(expected), "falta {expected} en {request}");
        }
    }

    #[test]
    fn an_answer_that_breaks_the_schema_is_refused_by_the_sdk() {
        let fake = serve(vec![(200, chat(r#"{"otra":"cosa"}"#))]);
        let error = SdkLlm::new(provider(fake.port, true))
            .complete("s", "p", "saludo_v1", &schema(), 100)
            .unwrap_err();
        assert!(error.contains("no respetó el formato"), "{error}");
    }

    #[test]
    fn without_provider_schemas_the_contract_travels_in_the_task() {
        let fake = serve(vec![(200, chat("Claro: {\"answer\":\"hola\"}"))]);
        let reply = SdkLlm::new(provider(fake.port, false))
            .complete("s", "p", "saludo_v1", &schema(), 100)
            .unwrap();
        assert!(
            reply.contains("hola"),
            "la respuesta vuelve tal cual; la valida quien la pidió"
        );
        let request = fake.seen.lock().unwrap()[0].clone();
        assert!(
            !request.contains("json_schema")
                && request.contains("Responde SOLO con un objeto JSON")
        );
    }

    #[test]
    fn provider_errors_and_missing_settings_are_explained() {
        let fake = serve(vec![(
            401,
            r#"{"error":{"message":"clave inválida"}}"#.into(),
        )]);
        let error = SdkLlm::new(provider(fake.port, true))
            .complete("s", "p", "n", &schema(), 100)
            .unwrap_err();
        assert!(
            error.contains("proveedor") || error.contains("modelo"),
            "{error}"
        );
        assert_eq!(
            SdkLlm::default()
                .complete("s", "p", "n", &schema(), 100)
                .unwrap_err(),
            "Falta configurar el modelo. Elige un proveedor de modelos."
        );
        let llm = SdkLlm::default();
        llm.set(Provider {
            model: String::new(),
            ..provider(1, true)
        });
        assert!(llm
            .complete("s", "p", "n", &schema(), 100)
            .unwrap_err()
            .contains("nombre del modelo"));
    }

    #[test]
    fn tutor_can_use_a_separate_model() {
        let fake = serve(vec![(200, chat("hola"))]);
        let mut p = provider(fake.port, false);
        p.agent_models[2] = "tutor-local".into();
        SdkLlm::new(p)
            .complete("s", "p", "explicacion_v1", &schema(), 100)
            .unwrap();
        assert!(fake.seen.lock().unwrap()[0].contains("tutor-local"));
    }

    #[test]
    fn the_transport_matches_each_provider() {
        let mut p = provider(1, true);
        assert_eq!(transport(&p)["output_token_parameter"], "max_tokens");
        p.base_url = "https://api.openai.com/v1/".into();
        let t = transport(&p);
        assert_eq!(
            (t["output_token_parameter"].as_str(), t["base_url"].as_str()),
            (
                Some("max_completion_tokens"),
                Some("https://api.openai.com/v1")
            )
        );
        p.kind = "anthropic".into();
        p.api_key = " ".into();
        let t = transport(&p);
        assert!(t.get("output_token_parameter").is_none() && t.get("api_key").is_none());
        p.api_key = "sk-ant".into();
        assert!(
            transport(&p).get("api_key").is_none(),
            "la clave de Anthropic viaja como cabecera"
        );
        p.kind = "hiveagents".into();
        p.context_window = Some(32_768);
        let t = transport(&p);
        assert_eq!(
            (t["context_window"].as_u64(), t["api_key"].as_str()),
            (Some(32_768), Some("sk-ant"))
        );
    }
}
