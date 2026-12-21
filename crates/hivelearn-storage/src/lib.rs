//! Persistencia de escritorio. Los JSON anteriores quedan intactos como respaldo.
use hivedb_core::{ColOp, HiveDB, PutOptions, ScanOptions};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};

pub struct Store(HiveDB);
pub fn open_db(dir: &Path) -> Result<HiveDB, String> {
    let path = dir.join("hivedb");
    if std::env::var("HIVELEARN_EMBEDDER").as_deref() == Ok("local") {
        #[cfg(feature = "hivedb-embed")]
        return HiveDB::open_with_options(
            path,
            hivedb_core::OpenOptions {
                embedder: Some(hivedb_embed::LocalEmbedder::shared().map_err(err)?),
                vector: None,
            },
        )
        .map_err(err);
        #[cfg(not(feature = "hivedb-embed"))]
        return Err("La búsqueda local requiere compilar con --features embeddings".into());
    }
    HiveDB::open(path).map_err(err)
}

fn err(e: impl std::fmt::Display) -> String {
    format!("Almacén de HiveLearn: {e}")
}
fn put(collection: &str, id: &str, doc: Value, version: u64) -> ColOp {
    ColOp::Put {
        collection: collection.into(),
        id: id.into(),
        doc,
        expected_version: Some(version),
    }
}
impl Store {
    pub fn open(
        dir: &Path,
        validate: impl Fn(&Value) -> Result<(), String>,
    ) -> Result<Self, String> {
        fs::create_dir_all(dir).map_err(err)?;
        let db = open_db(dir)?;
        if db
            .col_get("migration", "desktop_v1")
            .map_err(err)?
            .is_none()
        {
            let mut programs = BTreeMap::new();
            let mut paths = Vec::new();
            let history = dir.join("historial");
            if history.try_exists().map_err(err)? {
                for item in fs::read_dir(history).map_err(err)? {
                    let path = item.map_err(err)?.path();
                    if path.extension().is_some_and(|e| e == "json") {
                        paths.push(path)
                    }
                }
            }
            let current = dir.join("programa.json");
            if current.try_exists().map_err(err)? {
                paths.push(current.clone())
            }
            let mut active = Value::Null;
            for path in paths {
                let doc: Value = serde_json::from_slice(&fs::read(&path).map_err(err)?)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                validate(&doc)?;
                let id = doc["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Falta el identificador del programa")?
                    .to_owned();
                if doc["status"] != "closed" {
                    if path != current {
                        return Err(format!("Programa sin cerrar en {}", path.display()));
                    }
                    active = json!(id);
                }
                if programs
                    .insert(id.clone(), doc.clone())
                    .is_some_and(|old| old != doc)
                {
                    return Err(format!("Dos versiones incompatibles de {id}"));
                }
            }
            let mut ops: Vec<_> = programs
                .iter()
                .map(|(id, doc)| put("programs", id, doc.clone(), 0))
                .collect();
            ops.push(put("session", "local", json!({"active":active}), 0));
            ops.push(put(
                "migration",
                "desktop_v1",
                json!({"count":programs.len()}),
                0,
            ));
            db.col_batch(&ops).map_err(err)?;
        }
        Ok(Self(db))
    }
    pub fn active<T: DeserializeOwned>(&self) -> Result<Option<T>, String> {
        let session = self
            .0
            .col_get("session", "local")
            .map_err(err)?
            .ok_or("Falta el registro de sesión")?;
        match &session.doc["active"] {
            Value::Null => Ok(None),
            Value::String(id) => self
                .get(id)?
                .map(Some)
                .ok_or_else(|| format!("No se encontró el programa {id}")),
            _ => Err("Registro de sesión inválido".into()),
        }
    }
    pub fn get<T: DeserializeOwned>(&self, id: &str) -> Result<Option<T>, String> {
        self.0
            .col_get("programs", id)
            .map_err(err)?
            .map(|d| serde_json::from_value(d.doc).map_err(err))
            .transpose()
    }
    pub fn save(&self, id: &str, program: &impl Serialize, closed: bool) -> Result<(), String> {
        let session = self
            .0
            .col_get("session", "local")
            .map_err(err)?
            .ok_or("Falta el registro de sesión")?;
        let version = match session.doc["active"].as_str() {
            Some(active) if active == id => {
                self.0
                    .col_get("programs", id)
                    .map_err(err)?
                    .ok_or("Programa perdido")?
                    .version
            }
            None if !closed => 0,
            _ => return Err("El programa activo cambió".into()),
        };
        self.0
            .col_batch(&[
                put(
                    "programs",
                    id,
                    serde_json::to_value(program).map_err(err)?,
                    version,
                ),
                put(
                    "session",
                    "local",
                    json!({"active":(!closed).then_some(id)}),
                    session.version,
                ),
            ])
            .map_err(err)
    }
    pub fn history<T: DeserializeOwned>(&self) -> Result<Vec<T>, String> {
        self.0
            .col_scan("programs", &ScanOptions::default())
            .map_err(err)?
            .into_iter()
            .filter(|r| r.doc["status"] == "closed")
            .map(|r| serde_json::from_value(r.doc).map_err(err))
            .collect()
    }
    pub fn remember(&self, id: &str, text: &str) -> Result<(), String> {
        self.0
            .upsert_doc(&hivedb_core::IndexDoc::new(id).with_body(text))
            .map_err(err)
    }
    pub fn related<T: DeserializeOwned>(&self, topic: &str) -> Result<Vec<T>, String> {
        let hits = self
            .0
            .query_hybrid(
                hivedb_core::HybridQuery::default()
                    .with_text(topic)
                    .with_k(3),
            )
            .map_err(err)?;
        let mut rows = vec![];
        for hit in hits {
            if let Some(row) = self.get(&hit.id)? {
                rows.push(row)
            }
        }
        Ok(rows)
    }
    pub fn profile<T: DeserializeOwned>(&self) -> Result<Option<T>, String> {
        self.0
            .col_get("profiles", "local")
            .map_err(err)?
            .map(|r| serde_json::from_value(r.doc).map_err(err))
            .transpose()
    }
    pub fn save_profile(&self, profile: &impl Serialize) -> Result<(), String> {
        self.0
            .col_put(
                "profiles",
                "local",
                &serde_json::to_value(profile).map_err(err)?,
                PutOptions::default(),
            )
            .map_err(err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_once_and_never_resurrects_a_closed_session() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir(dir.join("historial")).unwrap();
        fs::write(
            dir.join("historial/a.json"),
            r#"{"id":"a","status":"closed"}"#,
        )
        .unwrap();
        fs::write(dir.join("programa.json"), r#"{"id":"b","status":"active"}"#).unwrap();
        let store = Store::open(dir, |_| Ok(())).unwrap();
        assert_eq!(store.active::<Value>().unwrap().unwrap()["id"], "b");
        assert!(store.save("c", &json!({}), false).is_err());
        store
            .save("b", &json!({"id":"b","status":"closed"}), true)
            .unwrap();
        store.remember("b", "matematicas algebra").unwrap();
        assert_eq!(store.related::<Value>("algebra").unwrap()[0]["id"], "b");
        store.save_profile(&json!({"name":"Ana"})).unwrap();
        drop(store);
        let store = Store::open(dir, |_| panic!()).unwrap();
        assert!(store.active::<Value>().unwrap().is_none());
        assert_eq!(store.history::<Value>().unwrap().len(), 2);
        assert_eq!(store.profile::<Value>().unwrap().unwrap()["name"], "Ana");
        assert!(dir.join("programa.json").exists());
    }
    #[test]
    fn failed_import_can_be_retried() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("programa.json");
        fs::write(&path, "{").unwrap();
        assert!(Store::open(tmp.path(), |_| Ok(())).is_err());
        fs::write(path, r#"{"id":"a","status":"active"}"#).unwrap();
        assert!(Store::open(tmp.path(), |_| Ok(()))
            .unwrap()
            .active::<Value>()
            .unwrap()
            .is_some());
    }
}
pub mod school;
