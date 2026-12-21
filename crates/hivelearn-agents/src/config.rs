//! Las claves y cabeceras se guardan en el llavero. El archivo local contiene las preferencias.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Proveedor listo para elegir: nombre, protocolo del SDK, dirección, si pide clave y si admite salida con esquema.
pub struct Preset {
    pub name: &'static str,
    pub kind: &'static str,
    pub base_url: &'static str,
    pub needs_key: bool,
    pub structured: bool,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "Anthropic",
        kind: "anthropic",
        base_url: "https://api.anthropic.com/v1",
        needs_key: true,
        structured: true,
    },
    Preset {
        name: "Gemini",
        kind: "gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        needs_key: true,
        structured: true,
    },
    Preset {
        name: "OpenAI",
        kind: "openai_compatible",
        base_url: "https://api.openai.com/v1",
        needs_key: true,
        structured: true,
    },
    Preset {
        name: "OpenRouter",
        kind: "openai_compatible",
        base_url: "https://openrouter.ai/api/v1",
        needs_key: true,
        structured: true,
    },
    Preset {
        name: "HiveAgents",
        kind: "hiveagents",
        base_url: "https://llm.hiveagents.io/v1",
        needs_key: true,
        structured: false,
    },
    Preset {
        name: "Ollama (local)",
        kind: "openai_compatible",
        base_url: "http://localhost:11434/v1",
        needs_key: false,
        structured: false,
    },
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    /// Protocolo del SDK: `openai_compatible`, `anthropic`, `gemini` o `hiveagents`.
    pub kind: String,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub agent_models: [String; 3],
    #[serde(default)]
    pub api_key: String,
    /// Pedir la respuesta con esquema JSON al proveedor. Los modelos locales suelen no admitirlo: entonces el
    /// esquema va en el texto de la tarea y la respuesta se valida igual.
    #[serde(default = "yes")]
    pub structured: bool,
    /// Ventana de contexto con la que HiveAgents carga el modelo (solo ese proveedor la usa).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Cabeceras propias del proveedor (las que Hive guarda cifradas junto a la clave).
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub headers: std::collections::HashMap<String, String>,
}

fn yes() -> bool {
    true
}

impl Provider {
    pub fn local(id: &str, context: u32) -> Self {
        Self {
            kind: "local_gguf".into(),
            model: id.into(),
            context_window: Some(context as u64),
            structured: true,
            ..Default::default()
        }
    }
    pub fn is_local(&self) -> bool {
        self.kind == "local_gguf"
    }
    /// Qué falta para poder llamar al modelo (vacío = listo).
    pub fn missing(&self) -> Option<&'static str> {
        if self.is_local() {
            return hivelearn_models::model(&self.model)
                .is_err()
                .then_some("Selecciona un modelo del catálogo");
        }
        if !["openai_compatible", "anthropic", "gemini", "hiveagents"].contains(&self.kind.as_str())
        {
            Some("Elige un proveedor de modelos.")
        } else if !(self.base_url.starts_with("http://") || self.base_url.starts_with("https://")) {
            Some("Escribe la dirección del proveedor (http:// o https://).")
        } else if self.model.trim().is_empty() {
            Some("Escribe el nombre del modelo.")
        } else {
            None
        }
    }

    pub fn ready(&self) -> bool {
        self.missing().is_none()
    }

    /// El preset que coincide con esta configuración, si lo hay.
    pub fn preset(&self) -> Option<usize> {
        PRESETS
            .iter()
            .position(|p| p.kind == self.kind && p.base_url == self.base_url.trim_end_matches('/'))
    }

    pub fn apply_preset(&mut self, index: usize) {
        if let Some(p) = PRESETS.get(index) {
            self.api_key.clear();
            self.agent_models = Default::default();
            self.kind = p.kind.into();
            self.base_url = p.base_url.into();
            self.structured = p.structured;
            self.context_window = None;
            self.headers.clear();
        }
    }
}

/// Carpeta de datos de la app: `HIVELEARN_DESKTOP_HOME` o `~/.hivelearn/desktop`.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("HIVELEARN_DESKTOP_HOME") {
        return PathBuf::from(dir);
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(
            || PathBuf::from(".hivelearn-desktop"),
            |home| PathBuf::from(home).join(".hivelearn").join("desktop"),
        )
}

#[cfg(not(test))]
fn vault(id: &str, value: Option<&str>) -> Result<String, String> {
    let fail = |e: keyring::Error| format!("No se pudo acceder al llavero de HiveLearn: {e}");
    let entry = keyring::Entry::new("HiveLearn", id).map_err(fail)?;
    if let Some(data) = value {
        entry.set_password(data).map_err(fail)?;
    }
    entry.get_password().map_err(fail)
}
#[cfg(test)]
fn vault(id: &str, value: Option<&str>) -> Result<String, String> {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
    };
    static DATA: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
    let mut data = DATA.lock().unwrap();
    if let Some(v) = value {
        data.insert(id.into(), v.into());
    }
    data.get(id)
        .cloned()
        .ok_or_else(|| "Entrada ausente".into())
}

pub fn load(dir: &Path, env: impl Fn(&str) -> Option<String>) -> Result<Provider, String> {
    let mut p = Provider::default();
    let path = dir.join("config.json");
    if path.try_exists().map_err(|e| e.to_string())? {
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        p = serde_json::from_value(doc.clone()).map_err(|e| e.to_string())?;
        if p.is_local() {
            return Ok(Provider::local(
                &p.model,
                p.context_window.unwrap_or(16384).clamp(4096, 32768) as u32,
            ));
        }
        if let Some(id) = doc["credential"].as_str() {
            let stored: Provider =
                serde_json::from_str(&vault(id, None)?).map_err(|e| e.to_string())?;
            if stored.kind != p.kind || stored.base_url != p.base_url {
                return Err(
                    "La dirección del proveedor cambió. Vuelve a configurar la clave.".into(),
                );
            }
            p.api_key = stored.api_key;
            p.headers = stored.headers;
        } else if !p.api_key.is_empty() || !p.headers.is_empty() {
            save(dir, &p)?;
        }
    }
    let endpoint = (p.kind.clone(), p.base_url.clone());
    let set = |name: &str, field: &mut String| {
        if let Some(v) = env(name).filter(|v| !v.trim().is_empty()) {
            *field = v.trim().into()
        }
    };
    set("HIVELEARN_LLM_KIND", &mut p.kind);
    set("HIVELEARN_LLM_BASE_URL", &mut p.base_url);
    if (p.kind.clone(), p.base_url.clone()) != endpoint {
        p.api_key.clear();
        p.headers.clear()
    }
    if env("HIVELEARN_LLM_MODEL").is_some_and(|v| !v.trim().is_empty()) {
        p.agent_models = Default::default();
    }
    set("HIVELEARN_LLM_MODEL", &mut p.model);
    set("HIVELEARN_LLM_API_KEY", &mut p.api_key);
    if let Some(v) = env("HIVELEARN_LLM_STRUCTURED") {
        p.structured = v != "0"
    }
    Ok(p)
}

pub fn save(dir: &Path, provider: &Provider) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    let fail = |e: std::io::Error| format!("No se pudo guardar la configuración: {e}");
    std::fs::create_dir_all(dir).map_err(fail)?;
    if provider.is_local()
        && (!provider.api_key.is_empty()
            || !provider.headers.is_empty()
            || provider.missing().is_some())
    {
        return Err("Configuración local inválida".into());
    }
    let mut doc = serde_json::to_value(provider).map_err(|e| e.to_string())?;
    doc.as_object_mut().unwrap().remove("api_key");
    doc.as_object_mut().unwrap().remove("headers");
    if !provider.api_key.is_empty() || !provider.headers.is_empty() {
        let identity = serde_json::to_vec(&(
            dir.canonicalize().map_err(fail)?,
            &provider.kind,
            &provider.base_url,
        ))
        .map_err(|e| e.to_string())?;
        let id = hex::encode(Sha256::digest(identity));
        let data = serde_json::to_string(provider).map_err(|e| e.to_string())?;
        if vault(&id, Some(&data))? != data {
            return Err("El llavero no confirmó la escritura".into());
        }
        doc["credential"] = id.into();
    }
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(fail)?;
    }
    file.write_all(&serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?)
        .map_err(fail)?;
    file.as_file().sync_all().map_err(fail)?;
    file.persist(dir.join("config.json"))
        .map_err(|e| fail(e.error))?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hivelearn-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn local_mode_has_no_remote_override_or_secret() {
        let dir = tempfile::tempdir().unwrap();
        let p = Provider::local("qwen3-4b", 8192);
        save(dir.path(), &p).unwrap();
        assert_eq!(load(dir.path(), |_| Some("remote".into())).unwrap(), p);
        assert!(p.ready());
    }
    #[test]
    fn it_says_what_is_missing_in_order() {
        let mut p = Provider::default();
        assert_eq!(p.missing(), Some("Elige un proveedor de modelos."));
        p.apply_preset(0);
        assert_eq!((p.kind.as_str(), p.preset()), ("anthropic", Some(0)));
        assert_eq!(p.missing(), Some("Escribe el nombre del modelo."));
        p.model = "un-modelo".into();
        assert!(p.ready());
        p.base_url = "ftp://x".into();
        assert!(p.missing().unwrap().contains("dirección"));
    }

    #[test]
    fn local_presets_do_not_ask_the_provider_for_a_schema() {
        let mut p = Provider {
            structured: true,
            ..Default::default()
        };
        p.apply_preset(
            PRESETS
                .iter()
                .position(|x| x.name.starts_with("Ollama"))
                .unwrap(),
        );
        assert!(!p.structured && !PRESETS[p.preset().unwrap()].needs_key);
    }

    #[test]
    fn it_round_trips_and_the_file_is_private() {
        let dir = tmp("save");
        let p = Provider {
            kind: "gemini".into(),
            base_url: "https://g/v1beta".into(),
            model: "m".into(),
            api_key: "secreta".into(),
            structured: true,
            ..Default::default()
        };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(load(&dir, |_| None).unwrap(), p);
        let file = std::fs::read_to_string(dir.join("config.json")).unwrap();
        assert!(!file.contains("secreta") && !file.contains("api_key"));
        let other = load(&dir, |k| {
            (k == "HIVELEARN_LLM_BASE_URL").then(|| "https://other".into())
        })
        .unwrap();
        assert!(other.api_key.is_empty());
        assert_eq!(load(&dir, |_| None).unwrap(), p);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(dir.join("config.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_environment_wins_over_the_file_and_nothing_saved_means_not_ready() {
        let dir = tmp("env");
        assert!(!load(&dir, |_| None).unwrap().ready());
        save(
            &dir,
            &Provider {
                kind: "gemini".into(),
                base_url: "https://g".into(),
                model: "viejo".into(),
                api_key: "k".into(),
                structured: true,
                ..Default::default()
            },
        )
        .unwrap();
        let p = load(&dir, |name| match name {
            "HIVELEARN_LLM_MODEL" => Some(" nuevo ".into()),
            "HIVELEARN_LLM_STRUCTURED" => Some("0".into()),
            "HIVELEARN_LLM_API_KEY" => Some("  ".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            (p.model.as_str(), p.api_key.as_str(), p.structured),
            ("nuevo", "k", false)
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Perfil del alumno: su nombre, el color de su abeja y si quiere el juego en silencio.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub color: usize,
    pub muted: bool,
    /// Sin música de fondo (los efectos siguen sonando).
    pub no_music: bool,
}

pub fn load_profile(dir: &Path) -> Profile {
    std::fs::read(dir.join("perfil.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

#[cfg(test)]
fn save_profile(dir: &Path, profile: &Profile) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join("perfil.json"),
        serde_json::to_vec_pretty(profile).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn the_profile_round_trips_and_a_missing_file_is_the_default() {
        let dir = std::env::temp_dir().join(format!("hivelearn-perfil-{}", std::process::id()));
        assert_eq!(load_profile(&dir), Profile::default());
        let profile = Profile {
            name: "Ana".into(),
            color: 2,
            muted: true,
            no_music: true,
        };
        save_profile(&dir, &profile).unwrap();
        assert_eq!(load_profile(&dir), profile);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
