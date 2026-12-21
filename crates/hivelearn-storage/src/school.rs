//! Institución local. La sesión autenticada vive exclusivamente en el proceso.
use super::{err, put};
use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use calamine::{open_workbook_auto, Reader};
use hivedb_core::{ColOp, HiveDB, PutOptions, ScanOptions};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeSet, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Admin,
    Teacher,
    Student,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub name: String,
    pub role: Role,
    pub owner: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub student: String,
    pub program: String,
    pub topic: String,
    pub score: Option<f64>,
    pub mastered: usize,
    pub total: usize,
    pub review: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dashboard {
    pub institution: String,
    pub user: Option<User>,
    pub users: Vec<User>,
    pub courses: Vec<String>,
    pub reports: Vec<Report>,
    pub preview: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Login(String, String, String),
    Create(String, String),
    Preview(String),
    Import,
    Course(String),
    Review(String, String, bool),
    Logout,
}

pub struct School {
    db: HiveDB,
    user: Option<User>,
    pending: Vec<(String, String)>,
}
fn name(raw: &str) -> Result<String, String> {
    let n = raw.trim().to_ascii_lowercase();
    if !(3..=48).contains(&n.len())
        || !n
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("Usa de 3 a 48 letras sin tilde, números o guiones para el usuario".into());
    }
    Ok(n)
}
fn account(user: &User, password: &str) -> Result<ColOp, String> {
    if !(10..=256).contains(&password.chars().count()) {
        return Err("La contraseña debe tener entre 10 y 256 caracteres".into());
    }
    let mut bytes = [0; 16];
    SystemRandom::new().fill(&mut bytes).map_err(err)?;
    let salt = SaltString::encode_b64(&bytes).map_err(err)?;
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(err)?
        .to_string();
    Ok(put(
        "accounts",
        &user.name,
        json!({"user":user,"hash":hash}),
        0,
    ))
}
impl School {
    pub fn open(dir: &Path) -> Result<Self, String> {
        Ok(Self {
            db: HiveDB::open(dir).map_err(err)?,
            user: None,
            pending: vec![],
        })
    }
    pub fn user(&self) -> Result<&User, String> {
        self.user.as_ref().ok_or_else(|| "Inicia sesión".into())
    }
    fn institution(&self) -> Result<String, String> {
        Ok(self
            .db
            .col_get("school", "main")
            .map_err(err)?
            .map(|v| v.doc["name"].as_str().unwrap_or_default().to_owned())
            .unwrap_or_default())
    }
    fn create(&self, rows: &[(String, String)]) -> Result<(), String> {
        let owner = self.user()?;
        let role = match owner.role {
            Role::Admin => Role::Teacher,
            Role::Teacher => Role::Student,
            _ => return Err("Acceso denegado".into()),
        };
        let mut ops = vec![];
        let mut seen = BTreeSet::new();
        for (n, password) in rows {
            let n = name(n)?;
            if !seen.insert(n.clone()) || self.db.col_get("accounts", &n).map_err(err)?.is_some() {
                return Err(format!("Usuario duplicado: {n}"));
            }
            ops.push(account(
                &User {
                    name: n,
                    role,
                    owner: owner.name.clone(),
                },
                password,
            )?);
        }
        self.db.col_batch(&ops).map_err(err)
    }
    pub fn run(&mut self, cmd: Command) -> Result<Dashboard, String> {
        match cmd {
            Command::Login(school, n, password) => {
                if self.user.is_some() {
                    return Err("Ya hay una sesión abierta".into());
                }
                let n = name(&n)?;
                let user = if self.institution()?.is_empty() {
                    if school.trim().is_empty() {
                        return Err("Indica el nombre de la institución".into());
                    }
                    let u = User {
                        name: n,
                        role: Role::Admin,
                        owner: String::new(),
                    };
                    self.db
                        .col_batch(&[
                            put("school", "main", json!({"name":school.trim()}), 0),
                            account(&u, &password)?,
                        ])
                        .map_err(err)?;
                    u
                } else {
                    let error = "Usuario o contraseña incorrectos";
                    let row = self.db.col_get("accounts", &n).map_err(err)?.ok_or(error)?;
                    let hash =
                        PasswordHash::new(row.doc["hash"].as_str().ok_or(error)?).map_err(err)?;
                    Argon2::default()
                        .verify_password(password.as_bytes(), &hash)
                        .map_err(|_| error)?;
                    serde_json::from_value(row.doc["user"].clone()).map_err(err)?
                };
                self.user = Some(user)
            }
            Command::Logout => {
                self.pending.clear();
                self.user = None
            }
            Command::Create(n, p) => self.create(&[(n, p)])?,
            Command::Preview(path) => {
                self.pending.clear();
                if self.user()?.role != Role::Teacher {
                    return Err("Solo para docentes".into());
                }
                let mut book = open_workbook_auto(path.trim()).map_err(err)?;
                let sheet = book
                    .worksheet_range_at(0)
                    .ok_or("El libro está vacío")?
                    .map_err(err)?;
                let mut rows = sheet.rows();
                let header = rows.next().ok_or("Sin encabezado")?;
                if header.len() < 2
                    || header[0].to_string() != "usuario"
                    || header[1].to_string() != "contraseña"
                {
                    return Err("Se esperan las columnas usuario y contraseña".into());
                }
                let mut pending = vec![];
                for row in rows {
                    if row.len() < 2 || pending.len() >= 250 {
                        return Err("Revisa las filas. El límite por lote es 250".into());
                    }
                    pending.push((name(&row[0].to_string())?, row[1].to_string()));
                }
                if pending.is_empty() {
                    return Err("No hay alumnos".into());
                }
                self.pending = pending;
            }
            Command::Import => {
                if self.user()?.role != Role::Teacher || self.pending.is_empty() {
                    return Err("Primero revisa el archivo".into());
                }
                self.create(&self.pending)?;
                self.pending.clear();
            }
            Command::Course(topic) => {
                let user = self.user()?;
                let topic = topic.trim();
                if user.role != Role::Teacher || !(2..=120).contains(&topic.chars().count()) {
                    return Err(
                        "Solo un docente puede asignar un tema de 2 a 120 caracteres".into(),
                    );
                }
                self.db
                    .col_put(
                        "courses",
                        &format!("{}:{topic}", user.name),
                        &json!({"teacher":user.name,"topic":topic}),
                        PutOptions::default(),
                    )
                    .map_err(err)?;
            }
            Command::Review(student, id, approved) => {
                let teacher = self.user()?;
                let user = self
                    .db
                    .col_get("accounts", &name(&student)?)
                    .map_err(err)?
                    .ok_or("Alumno desconocido")?;
                if teacher.role != Role::Teacher || user.doc["user"]["owner"] != teacher.name {
                    return Err("Acceso denegado".into());
                }
                let key = format!("{student}:{id}");
                let mut row = self
                    .db
                    .col_get("reports", &key)
                    .map_err(err)?
                    .ok_or("Informe desconocido")?;
                row.doc["review"] = json!(if approved { "Aprobado" } else { "Reforzar" });
                self.db
                    .col_put(
                        "reports",
                        &key,
                        &row.doc,
                        PutOptions {
                            expected_version: Some(row.version),
                        },
                    )
                    .map_err(err)?;
            }
        }
        self.dashboard()
    }
    pub fn record(&self, mut report: Report) -> Result<(), String> {
        let user = self.user()?;
        if user.role != Role::Student {
            return Err("Se requiere un alumno".into());
        }
        report.student = user.name.clone();
        report.review = "Pendiente".into();
        let key = format!("{}:{}", user.name, report.program);
        if self.db.col_get("reports", &key).map_err(err)?.is_none() {
            self.db
                .col_batch(&[put("reports", &key, json!(report), 0)])
                .map_err(err)?;
        }
        Ok(())
    }
    pub fn dashboard(&self) -> Result<Dashboard, String> {
        let mut d = Dashboard {
            institution: self.institution()?,
            user: self.user.clone(),
            preview: self.pending.iter().map(|(n, _)| n.clone()).collect(),
            ..Default::default()
        };
        let Some(user) = &self.user else { return Ok(d) };
        let mut visible = BTreeSet::new();
        if user.role != Role::Student {
            for row in self
                .db
                .col_scan("accounts", &ScanOptions::default())
                .map_err(err)?
            {
                let u: User = serde_json::from_value(row.doc["user"].clone()).map_err(err)?;
                if user.role == Role::Admin || u.owner == user.name {
                    visible.insert(u.name.clone());
                    d.users.push(u)
                }
            }
        } else {
            visible.insert(user.name.clone());
        }
        for row in self
            .db
            .col_scan("reports", &ScanOptions::default())
            .map_err(err)?
        {
            let r: Report = serde_json::from_value(row.doc).map_err(err)?;
            if visible.contains(&r.student) {
                d.reports.push(r)
            }
        }
        for row in self
            .db
            .col_scan("courses", &ScanOptions::default())
            .map_err(err)?
        {
            if user.role == Role::Admin
                || row.doc["teacher"] == user.owner
                || row.doc["teacher"] == user.name
            {
                if let Some(topic) = row.doc["topic"].as_str() {
                    d.courses.push(topic.into())
                }
            }
        }
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_accounts_and_reviews_are_scoped() {
        let tmp = tempfile::tempdir().unwrap();
        let mut school = School::open(tmp.path()).unwrap();
        let login = |n: &str| Command::Login("Colegio".into(), n.into(), "pass-test-123".into());
        let create = |n: &str| Command::Create(n.into(), "pass-test-123".into());
        assert_eq!(
            school.run(login("admin")).unwrap().user.unwrap().role,
            Role::Admin
        );
        school.run(create("teacher")).unwrap();
        school.run(create("other")).unwrap();
        school.run(Command::Logout).unwrap();
        assert!(school
            .run(Command::Login(
                "".into(),
                "teacher".into(),
                "invalid".into()
            ))
            .is_err());
        school.run(login("teacher")).unwrap();
        school.run(create("student")).unwrap();
        school.run(Command::Course("Matemáticas".into())).unwrap();
        school.run(Command::Logout).unwrap();
        assert_eq!(
            school.run(login("student")).unwrap().courses,
            ["Matemáticas"]
        );
        assert!(school.run(create("admin2")).is_err());
        school
            .record(Report {
                student: String::new(),
                program: "prg".into(),
                topic: "Matemáticas".into(),
                mastered: 1,
                total: 2,
                score: Some(50.),
                review: String::new(),
            })
            .unwrap();
        school.run(Command::Logout).unwrap();
        let other = school.run(login("other")).unwrap();
        assert!(other.users.is_empty() && other.reports.is_empty() && other.courses.is_empty());
        let review = Command::Review("student".into(), "prg".into(), true);
        assert!(school.run(review.clone()).is_err());
        school.run(Command::Logout).unwrap();
        school.run(login("teacher")).unwrap();
        assert_eq!(school.run(review).unwrap().reports[0].review, "Aprobado");
    }
}
