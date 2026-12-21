//! Proveedores y claves ya configurados en Hive (la app de escritorio «normal»): se leen de su HiveDB para no
//! tener que escribirlos otra vez. Mismos contratos que el gateway Rust del SDK (`hive-gateway/src/config.rs`):
//! colecciones `providers`, `models` y `secrets`, y secretos AES-256-GCM con la clave maestra del llavero.
//!
//! La base de Hive NUNCA se abre directamente: se copia a una carpeta temporal y se lee la copia, así no se
//! bloquea ni se modifica aunque Hive esté en marcha.

use crate::config::Provider;
use hivedb_core::{HiveDB, ScanOptions};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Un proveedor de Hive listo para usar: su conexión (sin modelo elegido) y los modelos que tiene habilitados.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub provider: Provider,
    /// Modelos de lenguaje habilitados (el activo primero) con su ventana de contexto.
    pub models: Vec<(String, Option<u64>)>,
}

impl Source {
    /// La conexión con un modelo concreto (o el primero si no se indica).
    pub fn with_model(&self, model: Option<&str>) -> Option<Provider> {
        let (id, context) = match model {
            Some(wanted) => self.models.iter().find(|(m, _)| m == wanted)?,
            None => self.models.first()?,
        };
        Some(Provider {
            model: wire_model(&self.id, id).to_string(),
            context_window: if self.provider.kind == "hiveagents" {
                context.or(self.provider.context_window)
            } else {
                None
            },
            ..self.provider.clone()
        })
    }
}

/// `HIVE_HOME` o `~/.hive`, el mismo directorio que usa Hive.
pub fn hive_home() -> Option<PathBuf> {
    std::env::var_os("HIVE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".hive")))
}

/// Algunos revendedores guardan el modelo con su prefijo; por el cable va sin él.
fn wire_model<'a>(provider: &str, model: &'a str) -> &'a str {
    if ["nvidia", "openrouter", "opencode-go", "groq", "modelscope"].contains(&provider) {
        model.strip_prefix(&format!("{provider}/")).unwrap_or(model)
    } else {
        model
    }
}

/// El catálogo de Hive guarda la raíz de la API; los transportes nativos necesitan la versión.
fn endpoint(provider: &str, base: Option<&str>) -> Option<String> {
    let base = base.map(str::trim).filter(|s| !s.is_empty());
    let (base, version) = match provider {
        "gemini" => (
            base.unwrap_or("https://generativelanguage.googleapis.com"),
            Some("v1beta"),
        ),
        "anthropic" => (base.unwrap_or("https://api.anthropic.com"), Some("v1")),
        _ => (base?, None),
    };
    let base = base.trim_end_matches('/');
    Some(match version {
        Some(v) if !base.ends_with("/v1") && !base.ends_with("/v1beta") => format!("{base}/{v}"),
        _ => base.to_string(),
    })
}

fn kind(provider: &str) -> Option<&'static str> {
    match provider {
        "anthropic" => Some("anthropic"),
        "gemini" => Some("gemini"),
        "hiveagents" => Some("hiveagents"),
        // Ollama nativo no está adaptado en el SDK, y los de voz no son modelos de lenguaje.
        "ollama" | "elevenlabs" | "local-tts" => None,
        _ => Some("openai_compatible"),
    }
}

/// ¿El proveedor admite que se le pida la respuesta con un esquema JSON?
fn structured(provider: &str) -> bool {
    matches!(provider, "anthropic" | "gemini" | "openai" | "openrouter")
}

// ── clave maestra y secretos (igual que el gateway Rust de Hive) ────────────────────────────────

fn environment_master_key(value: &str) -> Option<Vec<u8>> {
    // crypto.ts de Hive usa el UTF-8 de slice(0,32).padEnd(32,"0"), no hexadecimal.
    let units: Vec<u16> = value.encode_utf16().take(32).collect();
    let mut text = String::from_utf16_lossy(&units);
    text.extend(std::iter::repeat_n('0', 32 - units.len()));
    Some(text.into_bytes()).filter(|b| b.len() == 32)
}

fn hex_key(value: &str) -> Option<Vec<u8>> {
    hex::decode(value.trim()).ok().filter(|k| k.len() == 32)
}

#[cfg(target_os = "linux")]
fn keychain_key(name: &str) -> Option<Vec<u8>> {
    use dbus_secret_service::{EncryptionType, SecretService};
    // Bun guarda la clave con service = "hive" y la cuenta en username, account o name según el cliente.
    let service = SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, 10).ok()?;
    let found = service
        .search_items(HashMap::from([("service", "hive")]))
        .ok()?;
    let mut keys: Vec<Vec<u8>> = Vec::new();
    for item in found.unlocked.into_iter().chain(found.locked) {
        let Ok(attributes) = item.get_attributes() else {
            continue;
        };
        if !["username", "account", "name"]
            .iter()
            .any(|f| attributes.get(*f).is_some_and(|v| v == name))
        {
            continue;
        }
        if item.unlock().is_err() {
            continue;
        }
        if let Some(key) = item
            .get_secret()
            .ok()
            .and_then(|s| String::from_utf8(s).ok())
            .and_then(|s| hex_key(&s))
        {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    // Dos claves distintas para el mismo perfil: no se adivina cuál es la buena.
    if keys.len() == 1 {
        keys.pop()
    } else {
        None
    }
}

#[cfg(not(target_os = "linux"))]
fn keychain_key(_: &str) -> Option<Vec<u8>> {
    None
}

fn master_key(home: &Path) -> Option<Vec<u8>> {
    if let Some(key) = std::env::var("HIVE_MASTER_KEY")
        .ok()
        .filter(|k| !k.is_empty())
    {
        return environment_master_key(&key);
    }
    let digest = hex::encode(Sha256::digest(
        std::fs::canonicalize(home)
            .ok()?
            .to_string_lossy()
            .as_bytes(),
    ));
    let name = format!("master-key:{}", &digest[..16]);
    keychain_key(&name)
        .or_else(|| {
            keyring::Entry::new("hive", &name)
                .ok()
                .and_then(|e| e.get_password().ok())
                .and_then(|v| hex_key(&v))
        })
        .or_else(|| {
            std::fs::read_to_string(home.join(".master.key"))
                .ok()
                .and_then(|v| hex_key(&v))
        })
}

fn decrypt(key: &[u8], ciphertext: &str, iv: &str) -> Option<String> {
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
    let (data, tag) = ciphertext.split_once(':')?;
    let mut bytes = hex::decode(data).ok()?;
    bytes.extend(hex::decode(tag).ok()?);
    let nonce: [u8; 12] = hex::decode(iv).ok()?.try_into().ok()?;
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?);
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut bytes,
        )
        .ok()?;
    String::from_utf8(plain.to_vec()).ok()
}

fn secret(db: &HiveDB, key: Option<&[u8]>, name: &str) -> Option<String> {
    let row = db.col_get("secrets", name).ok()??;
    decrypt(
        key?,
        row.doc["ciphertext"].as_str()?,
        row.doc["iv"].as_str()?,
    )
}

fn docs(db: &HiveDB, collection: &str) -> Vec<Value> {
    db.col_scan(collection, &ScanOptions::default())
        .map(|rows| rows.into_iter().map(|e| e.doc).collect())
        .unwrap_or_default()
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Lo que ofrece una HiveDB ya abierta: proveedores de lenguaje habilitados, con clave descifrable (o sin
/// necesitarla) y al menos un modelo habilitado.
fn sources_of(db: &HiveDB, master: Option<&[u8]>) -> Vec<Source> {
    let models = docs(db, "models");
    let mut out = Vec::new();
    for p in docs(db, "providers") {
        let Some(id) = p["id"].as_str() else { continue };
        if p["enabled"] != true {
            continue;
        }
        let (Some(kind), Some(base_url)) = (kind(id), endpoint(id, p["base_url"].as_str())) else {
            continue;
        };
        let api_key = secret(db, master, &format!("provider:{id}:api_key")).unwrap_or_default();
        let local = base_url.contains("localhost") || base_url.contains("127.0.0.1");
        if api_key.is_empty() && !local {
            continue;
        }
        let headers: HashMap<String, String> =
            secret(db, master, &format!("provider:{id}:headers"))
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
        let mut list: Vec<(bool, String, Option<u64>)> = models
            .iter()
            .filter(|m| {
                m["provider_id"] == id
                    && m["enabled"] == true
                    && m["model_type"].as_str().is_none_or(|t| t == "llm")
            })
            .filter_map(|m| {
                Some((
                    m["active"] == true,
                    m["id"].as_str()?.to_string(),
                    m["context_window"].as_u64().filter(|n| *n > 0),
                ))
            })
            .collect();
        list.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        if list.is_empty() {
            continue;
        }
        out.push(Source {
            id: id.to_string(),
            name: p["name"].as_str().unwrap_or(id).to_string(),
            provider: Provider {
                kind: kind.into(),
                base_url,
                model: String::new(),
                api_key,
                structured: structured(id),
                context_window: p["num_ctx"].as_u64().filter(|n| *n > 0),
                headers,
                agent_models: Default::default(),
            },
            models: list
                .into_iter()
                .map(|(_, id, context)| (id, context))
                .collect(),
        });
    }
    // HiveAgents primero (es el proveedor de la casa); el resto, por nombre.
    out.sort_by(|a, b| {
        (a.id != "hiveagents")
            .cmp(&(b.id != "hiveagents"))
            .then(a.name.cmp(&b.name))
    });
    out
}

/// Lee los proveedores de la Hive instalada en `home`. Vacío si no hay Hive, no se puede copiar o no hay nada útil.
pub fn read(home: &Path) -> Vec<Source> {
    let db_path = std::env::var_os("HIVE_DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("data/hivedb"));
    if !db_path.join("collections.redb").is_file() {
        return Vec::new();
    }
    let copy = std::env::temp_dir().join(format!("hivelearn-hive-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&copy);
    let sources = copy_dir(&db_path, &copy)
        .ok()
        .and_then(|()| HiveDB::open(&copy).ok())
        .map(|db| sources_of(&db, master_key(home).as_deref()))
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(&copy);
    sources
}

/// El proveedor con el que arrancar si aún no hay ninguno configurado: HiveAgents, luego Gemini, luego DeepSeek.
pub fn preferred(sources: &[Source]) -> Option<Provider> {
    ["hiveagents", "gemini", "deepseek"]
        .iter()
        .find_map(|id| sources.iter().find(|s| s.id == *id))
        .or(sources.first())
        .and_then(|s| s.with_model(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hivedb_core::PutOptions;
    use serde_json::json;

    const KEY: [u8; 32] = [7; 32];

    /// Cifra como `crypto.ts` de Hive: AES-256-GCM, `hex(datos):hex(tag)` e IV en hex.
    fn encrypt(plain: &str) -> Value {
        use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
        let iv = [3u8; 12];
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &KEY).unwrap());
        let mut data = plain.as_bytes().to_vec();
        let tag = key
            .seal_in_place_separate_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut data)
            .unwrap();
        json!({ "ciphertext": format!("{}:{}", hex::encode(data), hex::encode(tag.as_ref())), "iv": hex::encode(iv) })
    }

    fn hive() -> HiveDB {
        let db = HiveDB::open_temp().unwrap();
        let put = |collection: &str, id: &str, doc: Value| {
            db.col_put(collection, id, &doc, PutOptions::default())
                .unwrap();
        };
        put(
            "providers",
            "hiveagents",
            json!({ "id": "hiveagents", "name": "HiveAgents", "base_url": "https://llm.hiveagents.io/v1", "enabled": true, "num_ctx": 40000 }),
        );
        put(
            "providers",
            "gemini",
            json!({ "id": "gemini", "name": "Google Gemini", "base_url": null, "enabled": true }),
        );
        put(
            "providers",
            "deepseek",
            json!({ "id": "deepseek", "name": "DeepSeek", "base_url": "https://api.deepseek.com/v1", "enabled": true }),
        );
        put(
            "providers",
            "openai",
            json!({ "id": "openai", "name": "OpenAI", "base_url": "https://api.openai.com/v1", "enabled": false }),
        );
        put(
            "providers",
            "mistral",
            json!({ "id": "mistral", "name": "Mistral", "base_url": "https://api.mistral.ai/v1", "enabled": true }),
        );
        put(
            "providers",
            "elevenlabs",
            json!({ "id": "elevenlabs", "name": "ElevenLabs", "base_url": "https://api.elevenlabs.io/v1", "enabled": true }),
        );
        for (id, provider, active, kind, context) in [
            ("qwen-35b.gguf", "hiveagents", false, "llm", 65536),
            ("qwen-9b.gguf", "hiveagents", true, "llm", 32768),
            ("gemini-flash", "gemini", true, "llm", 1000000),
            ("gemini-live", "gemini", true, "realtime", 0),
            ("gemini-off", "gemini", true, "llm", 0),
            ("deepseek-chat", "deepseek", false, "llm", 0),
            ("mistral-large", "mistral", true, "llm", 0),
            ("voz", "elevenlabs", true, "tts", 0),
        ] {
            put(
                "models",
                id,
                json!({ "id": id, "provider_id": provider, "active": active, "enabled": id != "gemini-off", "model_type": kind, "context_window": context }),
            );
        }
        for (name, value) in [
            ("provider:hiveagents:api_key", "ha-clave"),
            ("provider:gemini:api_key", "g-clave"),
            ("provider:deepseek:api_key", "d-clave"),
            ("provider:deepseek:headers", r#"{"x-extra":"1"}"#),
            ("provider:elevenlabs:api_key", "e-clave"),
        ] {
            put("secrets", name, encrypt(value));
        }
        db
    }

    #[test]
    fn it_lists_enabled_language_providers_with_their_decrypted_keys_and_models() {
        let sources = sources_of(&hive(), Some(&KEY));
        assert_eq!(
            sources.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["hiveagents", "deepseek", "gemini"],
            "HiveAgents primero; sin clave, deshabilitados o de voz, fuera"
        );
        let ha = &sources[0];
        assert_eq!(
            (
                ha.provider.kind.as_str(),
                ha.provider.api_key.as_str(),
                ha.provider.structured
            ),
            ("hiveagents", "ha-clave", false)
        );
        assert_eq!(
            ha.models,
            vec![
                ("qwen-9b.gguf".to_string(), Some(32768)),
                ("qwen-35b.gguf".to_string(), Some(65536))
            ],
            "el modelo activo va primero"
        );
        let gemini = &sources[2];
        assert_eq!(
            gemini.provider.base_url, "https://generativelanguage.googleapis.com/v1beta",
            "sin base_url, el de Gemini con su versión"
        );
        assert_eq!(
            gemini.models,
            vec![("gemini-flash".to_string(), Some(1000000))],
            "ni el de voz en vivo ni el deshabilitado"
        );
        assert!(gemini.provider.structured);
        assert_eq!(sources[1].provider.headers["x-extra"], "1");
    }

    #[test]
    fn picking_a_model_completes_the_connection() {
        let sources = sources_of(&hive(), Some(&KEY));
        let big = sources[0].with_model(Some("qwen-35b.gguf")).unwrap();
        assert_eq!(
            (big.model.as_str(), big.context_window),
            ("qwen-35b.gguf", Some(65536))
        );
        assert!(big.ready());
        assert_eq!(sources[0].with_model(Some("no-existe")), None);
        let deepseek = sources[1].with_model(None).unwrap();
        assert_eq!(
            (
                deepseek.model.as_str(),
                deepseek.context_window,
                deepseek.kind.as_str()
            ),
            ("deepseek-chat", None, "openai_compatible")
        );
    }

    #[test]
    fn without_the_master_key_nothing_remote_is_offered() {
        assert!(sources_of(&hive(), None).is_empty());
        assert!(
            sources_of(&hive(), Some(&[9; 32])).is_empty(),
            "con otra clave los secretos no se abren"
        );
    }

    #[test]
    fn the_house_provider_is_preferred_then_gemini_then_deepseek() {
        let mut sources = sources_of(&hive(), Some(&KEY));
        assert_eq!(preferred(&sources).unwrap().model, "qwen-9b.gguf");
        sources.remove(0);
        assert_eq!(preferred(&sources).unwrap().kind, "gemini");
        sources.retain(|s| s.id == "deepseek");
        assert_eq!(preferred(&sources).unwrap().model, "deepseek-chat");
        assert_eq!(preferred(&[]), None);
    }

    #[test]
    fn endpoints_kinds_and_wire_names_follow_hive() {
        assert_eq!(
            endpoint("anthropic", Some("https://api.anthropic.com")).as_deref(),
            Some("https://api.anthropic.com/v1")
        );
        assert_eq!(
            endpoint("gemini", Some("https://g.example/v1beta/")).as_deref(),
            Some("https://g.example/v1beta")
        );
        assert_eq!(
            endpoint("deepseek", None),
            None,
            "un compatible sin dirección no sirve"
        );
        assert_eq!(
            (kind("deepseek"), kind("ollama"), kind("local-tts")),
            (Some("openai_compatible"), None, None)
        );
        assert_eq!(wire_model("openrouter", "openrouter/x/y"), "x/y");
        assert_eq!(wire_model("gemini", "gemini/x"), "gemini/x");
    }

    #[test]
    fn a_missing_hive_gives_nothing_and_the_env_key_matches_hive_padding() {
        assert!(read(Path::new("/no/existe")).is_empty());
        assert_eq!(
            environment_master_key("abc").unwrap(),
            b"abc00000000000000000000000000000".to_vec()
        );
        assert_eq!(
            environment_master_key("abcdefghijklmnopqrstuvwxyz0123456789").unwrap(),
            b"abcdefghijklmnopqrstuvwxyz012345".to_vec()
        );
    }
}
