//! A transaction publishes a revision and moves its project head together.
//! The database contains evidence digests, never the original file contents.
use crate::procedure::{self, Step};
use rusqlite::{Connection, OptionalExtension as _, TransactionBehavior, params};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("store: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("record: {0}")]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, Error>;
pub(crate) fn require(ok: bool, why: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::Invalid(why)) }
}
pub(crate) fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Invalid("required text missing"))
}
#[must_use]
pub fn database() -> PathBuf {
    std::env::var_os("PBRAIN_HOME")
        .map_or_else(
            || crate::util::xdg("XDG_DATA_HOME", ".local/share").join("pbrain"),
            PathBuf::from,
        )
        .join("state.db")
}
pub struct Engine {
    db: Connection,
    root: PathBuf,
    scope: String,
}

pub(crate) struct Revision {
    pub id: i64,
    pub status: String,
    pub body: Value,
}

pub(crate) fn head(db: &Connection, scope: &str, name: &str) -> Result<Option<Revision>> {
    let row=db.query_row("SELECT r.id,status,body FROM revisions r JOIN heads h ON h.rev=r.id WHERE h.scope=? AND h.name=?",
        params![scope,name],|r|Ok((r.get(0)?,r.get(1)?,r.get::<_,String>(2)?))).optional()?;
    row.map(|(id, status, text)| {
        Ok(Revision {
            id,
            status,
            body: serde_json::from_str(&text)?,
        })
    })
    .transpose()
}

pub(crate) struct Project<'a> {
    pub db: &'a Connection,
    pub scope: &'a str,
    pub root: &'a Path,
}

impl Project<'_> {
    pub fn publish(&self, name: &str, status: &str, body: &Value, source: &str) -> Result<i64> {
        let db = self.db;
        db.execute(
            "INSERT INTO revisions(scope,name,status,body,source,previous)
          VALUES(?1,?2,?3,?4,?5,(SELECT rev FROM heads WHERE scope=?1 AND name=?2))",
            params![self.scope, name, status, body.to_string(), source],
        )?;
        let id = db.last_insert_rowid();
        db.execute(
            "INSERT OR REPLACE INTO heads VALUES(?,?,?)",
            params![self.scope, name, id],
        )?;
        if let Some(content) = body.get("content").and_then(Value::as_str) {
            db.execute(
                "INSERT INTO knowledge(rowid,scope,name,body) VALUES(?,?,?,?)",
                params![id, self.scope, name, content],
            )?;
        }
        Ok(id)
    }

    fn observe(&self, v: &Value) -> Result<Value> {
        let source = string(v, "source")?;
        require(crate::knowledge::key(source), "invalid source")?;
        let steps: Vec<Step> = serde_json::from_value(v.get("steps").cloned().unwrap_or_default())?;
        let step = procedure::verify(self.root, string(v, "text")?, &steps, string(v, "answer")?)?;
        let name = format!("count-{}", step.op.word());
        let evidence = blake3::hash(step.path.as_bytes()).to_hex().to_string();
        let previous = head(self.db, self.scope, &name)?;
        require(
            !previous
                .as_ref()
                .is_some_and(|r| matches!(r.status.as_str(), "deprecated" | "archived")),
            "action retired, undo to learn again",
        )?;
        let mut samples = previous
            .as_ref()
            .and_then(|r| r.body.get("samples"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !samples.iter().any(|p| p.as_str() == Some(&evidence)) && samples.len() < 8 {
            samples.push(json!(evidence));
        }
        let status = if samples.len() >= 2 {
            "active"
        } else {
            "candidate"
        };
        let body = json!({"op":step.op,"slot":"project_text","samples":samples});
        let id = match previous {
            Some(r) if r.body == body && r.status == status => r.id,
            _ => self.publish(&name, status, &body, source)?,
        };
        Ok(json!({"action":name,"status":status,"revision":id,"verified":true}))
    }

    fn route(&self, v: &Value, execute: bool) -> Result<Value> {
        let start = Instant::now();
        let step =
            procedure::parse(string(v, "text")?).ok_or(Error::Invalid("no exact typed match"))?;
        let name = format!("count-{}", step.op.word());
        let r = head(self.db, self.scope, &name)?
            .ok_or(Error::Invalid("no matching action in this project"))?;
        require(
            r.body.get("op") == Some(&json!(step.op)),
            "procedure mismatch",
        )?;
        if !execute {
            return Ok(
                json!({"action":name,"status":r.status,"revision":r.id,"reason":"typed file slot, project scope and count operation match","effect":"read one project file","path":step.path}),
            );
        }
        require(r.status == "active", "action needs distinct local evidence")?;
        let data = procedure::project_text(self.root, &step.path);
        let micros = i64::try_from(start.elapsed().as_micros()).unwrap_or(i64::MAX);
        if recording() {
            self.db.execute(
                "INSERT INTO runs(scope,rev,outcome,micros) VALUES(?,?,?,?)",
                params![
                    self.scope,
                    r.id,
                    if data.is_ok() { "ok" } else { "unavailable" },
                    micros
                ],
            )?;
        }
        let result = step.op.apply(&data?);
        Ok(
            json!({"action":name,"status":r.status,"revision":r.id,"text":result.to_string(),"inference":0,"tokens":0}),
        )
    }

    fn undo(&self, v: &Value) -> Result<Value> {
        let id = v
            .get("revision")
            .and_then(Value::as_i64)
            .ok_or(Error::Invalid("supply revision"))?;
        let (name,prev):(String,Option<i64>)=self.db.query_row(
            "SELECT r.name,previous FROM revisions r JOIN heads h ON h.rev=r.id WHERE r.scope=? AND r.id=?",
            params![self.scope,id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(Error::Invalid("revision is not current"))?;
        if let Some(rev) = prev {
            self.db
                .execute("UPDATE heads SET rev=? WHERE rev=?", params![rev, id])?;
        } else {
            self.db.execute("DELETE FROM heads WHERE rev=?", [id])?;
        }
        Ok(json!({"action":name,"undone":id,"revision":prev,"external_effects_reverted":false}))
    }

    fn list(&self, op: &str) -> Result<Value> {
        let sql = if op == "history" {
            "SELECT name,id,status,source,created FROM revisions WHERE scope=? ORDER BY id DESC LIMIT 200"
        } else {
            "SELECT r.name,r.id,status,source,created FROM revisions r JOIN heads h ON h.rev=r.id WHERE r.scope=? AND r.name LIKE 'count-%' ORDER BY r.name LIMIT 200"
        };
        let mut stmt = self.db.prepare(sql)?;
        let rows=stmt.query_map([self.scope],|r|Ok(json!({"action":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,
            "status":r.get::<_,String>(2)?,"source":r.get::<_,String>(3)?,"created":r.get::<_,i64>(4)?})))?;
        Ok(json!({(op):rows.collect::<rusqlite::Result<Vec<_>>>()?}))
    }

    fn dispatch(&self, v: &Value) -> Result<Value> {
        let op = string(v, "op")?;
        if !matches!(
            op,
            "actions" | "history" | "explain" | "stats" | "memory" | "skills" | "inspect"
        ) {
            require(
                v.get("consent") == Some(&Value::Bool(true)),
                "explicit consent required",
            )?;
        }
        match op {
            "memory"|"skills"=>self.search(v,op),
            "inspect"=>{
                let (name,r)=self.current(crate::knowledge::revision(v)?)?;
                Ok(json!({"name":name,"revision":r.id,"status":r.status,"body":r.body}))
            }
            "forget"|"correct"=>{
                let (name,r)=self.current(crate::knowledge::revision(v)?)?;
                let status=if op=="forget"{"archived"}else{"deprecated"};
                let id=self.publish(&name,status,&r.body,"user")?;
                Ok(json!({"name":name,"status":status,"revision":id}))
            }
            "learn"=>{require(recording(),"learning disabled")?;self.note(v)}
            "verify"=>self.review(v),
            "import"=>{require(recording(),"learning disabled")?;self.import(v)}
            "export"=>self.export(v),
            "observe"=>{require(recording(),"learning disabled")?; self.observe(v)}
            "run"|"explain"=>self.route(v,op=="run"),
            "history"|"actions"=>self.list(op),
            "undo"=>self.undo(v),
            "stats"=>Ok(self.db.query_row("SELECT count(*),coalesce(sum(outcome='ok'),0),coalesce(sum(micros),0) FROM runs WHERE scope=?",[self.scope],|r|Ok(json!({"runs":r.get::<_,i64>(0)?,"successful":r.get::<_,i64>(1)?,"micros":r.get::<_,i64>(2)?})))?),
            _=>Err(Error::Invalid("unsupported operation"))
        }
    }
}

fn recording() -> bool {
    !crate::util::var("RECORD").is_ok_and(|s| s == "off")
        && !std::env::var("PBRAIN_RECORD").is_ok_and(|s| s == "off")
}

impl Engine {
    /// # Errors
    /// Reports invalid directories, schema mismatch and database errors.
    pub fn open(path: &Path, root: &Path) -> Result<Self> {
        use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
        let root = root.canonicalize()?;
        let meta = root.metadata()?;
        require(meta.is_dir(), "invalid project")?;
        let mut hash = blake3::Hasher::new();
        hash.update(root.as_os_str().as_encoded_bytes());
        hash.update(&meta.dev().to_le_bytes());
        hash.update(&meta.ino().to_le_bytes());
        let scope = hash.finalize().to_hex().to_string();
        if let Some(parent) = path.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        if !path.try_exists()? {
            match std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(path)
            {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => {}
            }
        }
        require(path.symlink_metadata()?.is_file(), "invalid database")?;
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        require(version <= 1, "database is newer than this installation")?;
        if version == 0 {
            db.execute_batch(include_str!("schema.sql"))?;
        }
        Ok(Self { db, root, scope })
    }

    /// # Errors
    /// Refuses incompatible frames, invalid operations and missing grants.
    pub fn request(&mut self, v: &Value) -> Result<Value> {
        require(v.get("version") == Some(&json!(1)), "expected protocol v1")?;
        require(
            crate::learn::on() && !std::env::var("PBRAIN_LEARN").is_ok_and(|s| s == "off"),
            "learning disabled",
        )?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = Project {
            db: &tx,
            scope: &self.scope,
            root: &self.root,
        }
        .dispatch(v)?;
        tx.commit()?;
        Ok(result)
    }
}
