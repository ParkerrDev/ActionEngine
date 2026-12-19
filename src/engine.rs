//! A transaction publishes a revision and moves its project head together.
//! The database contains evidence digests, never the original file contents.
use crate::synthesis::{self, Task};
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
    std::env::var_os("ACTIONSHELLENGINE_HOME")
        .map_or_else(
            || crate::util::xdg("XDG_DATA_HOME", ".local/share").join("actionshellengine"),
            PathBuf::from,
        )
        .join("state.db")
}
pub struct Engine {
    db: Connection,
    root: PathBuf,
    directory: std::fs::File,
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
    pub root: &'a std::fs::File,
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
        let task = Task::parse(string(v, "text")?).ok_or(Error::Invalid("unrecognized request"))?;
        task.verify(self.root, v)?;
        let name = task.name();
        let previous = head(self.db, self.scope, &name)?;
        require(
            !previous.as_ref().is_some_and(|r| {
                matches!(r.status.as_str(), "deprecated" | "archived" | "quarantined")
            }),
            "action retired, undo to learn again",
        )?;
        let body = task.definition(previous.as_ref().map(|r| &r.body))?;
        let status = if synthesis::supported(&body) {
            "active"
        } else {
            "candidate"
        };
        let id = match previous {
            Some(r) if r.status == "optimized" && status == "active" => r.id,
            Some(r) if r.body == body && r.status == status => r.id,
            _ => self.publish(&name, status, &body, source)?,
        };
        Ok(json!({"action":name,"status":status,"revision":id,"verified":true}))
    }

    pub(crate) fn route(&self, v: &Value, execute: bool) -> Result<Value> {
        let task = Task::parse(string(v, "text")?).ok_or(Error::Invalid("no exact typed match"))?;
        let name = task.name();
        let r = head(self.db, self.scope, &name)?
            .ok_or(Error::Invalid("no matching action in this project"))?;
        let shape = task.shape();
        require(
            r.body.get("shape").is_none_or(|record| *record == shape)
                && r.body.get("op") == shape.pointer("/nodes/0/reduce"),
            "procedure mismatch",
        )?;
        let enabled = matches!(r.status.as_str(), "active" | "optimized")
            && crate::lifecycle::valid(&name, &r)?;
        if !execute {
            return Ok(json!({"action":name,"status":r.status,"revision":r.id,
                "reason":if enabled{"Exact typed match supported by distinct verified inputs."}else{"Inactive or missing distinct local evidence."},
                "strategy":if enabled{"action"}else{"ask"},"fallback":"Ask before using a model.",
                "effect":"read project text","path":task.steps.first().map(|s|&s.path),"reads":task.steps,
                "permissions":["project.read"],"samples":r.body.get("samples").and_then(Value::as_array).map(Vec::len)}));
        }
        require(enabled, "action needs distinct local evidence")?;
        let result = task.evaluate(self.root, r.status == "optimized", false)?;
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

    fn retire(&self, v: &Value, op: &str) -> Result<Value> {
        let (name, r) = self.current(crate::knowledge::revision(v)?)?;
        let status = if op == "forget" {
            "archived"
        } else {
            "deprecated"
        };
        let id = self.publish(&name, status, &r.body, "user")?;
        Ok(json!({"name":name,"status":status,"revision":id}))
    }

    fn dispatch(&self, v: &Value) -> Result<Value> {
        let op = string(v, "op")?;
        if !matches!(
            op,
            "actions"
                | "history"
                | "explain"
                | "stats"
                | "memory"
                | "skills"
                | "inspect"
                | "suggest"
                | "mine"
        ) {
            require(
                v.get("consent") == Some(&Value::Bool(true)),
                "explicit consent required",
            )?;
        }
        if matches!(
            op,
            "learn" | "import" | "observe" | "verify" | "optimize" | "feedback" | "archive"
        ) {
            require(recording(), "recording disabled")?;
        }
        match op {
            "memory" | "skills" => self.search(v, op),
            "inspect" => {
                let (name, r) = self.current(crate::knowledge::revision(v)?)?;
                Ok(json!({"name":name,"revision":r.id,"status":r.status,"body":r.body}))
            }
            "forget" | "correct" => self.retire(v, op),
            "learn" => self.note(v),
            "verify" => self.review(v),
            "import" => self.import(v),
            "export" => self.export(v),
            "observe" => self.observe(v),
            "run" | "explain" => self.route(v, op == "run"),
            "history" | "actions" => self.list(op),
            "undo" => self.undo(v),
            "optimize" => self.optimize(v),
            "stats" => self.stats(),
            "suggest" => self.suggest(v),
            "mine" => self.mine(),
            "archive" => self.archive(v),
            "feedback" => {
                require(
                    matches!(
                        v.get("outcome").and_then(Value::as_str),
                        Some("cancelled" | "failure" | "unknown")
                    ),
                    "expected non-success outcome",
                )?;
                Ok(json!({"recorded":true}))
            }
            _ => Err(Error::Invalid("unsupported operation")),
        }
    }
}

fn recording() -> bool {
    !crate::util::disabled("RECORD")
}

impl Engine {
    /// # Errors
    /// Reports invalid directories, schema mismatch and database errors.
    pub fn open(path: &Path, root: &Path) -> Result<Self> {
        use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
        let root = root.canonicalize()?;
        let directory = std::fs::File::open(&root)?;
        let meta = directory.metadata()?;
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
        db.execute_batch(crate::usage::SCHEMA)?;
        Ok(Self {
            db,
            root,
            directory,
            scope,
        })
    }

    // An RPC client can outlive a checkout or mount. Never reopen a new
    // project under the previous scope, even when its pathname is identical.
    fn check_root(&self) -> Result<()> {
        use std::os::unix::fs::MetadataExt as _;
        let current = self.root.symlink_metadata()?;
        let original = self.directory.metadata()?;
        require(
            current.is_dir() && current.dev() == original.dev() && current.ino() == original.ino(),
            "project directory changed, reopen the session",
        )
    }

    /// # Errors
    /// Refuses incompatible frames, invalid operations and missing grants.
    pub fn request(&mut self, v: &Value) -> Result<Value> {
        require(v.get("version") == Some(&json!(1)), "expected protocol v1")?;
        require(crate::learn::on(), "learning disabled")?;
        self.check_root()?;
        let mode = match string(v, "op")? {
            "explain" | "suggest" | "actions" | "history" | "inspect" | "stats" | "mine"
            | "memory" | "skills" | "export" => TransactionBehavior::Deferred,
            _ => TransactionBehavior::Immediate,
        };
        let tx = self.db.transaction_with_behavior(mode)?;
        let start = Instant::now();
        let project = Project {
            db: &tx,
            scope: &self.scope,
            root: &self.directory,
        };
        tx.execute_batch("SAVEPOINT request")?;
        let result = project.dispatch(v);
        if result.is_err() {
            tx.execute_batch("ROLLBACK TO request")?;
        }
        tx.execute_batch("RELEASE request")?;
        if recording() {
            project.audit(v, &result, start)?;
        }
        tx.commit()?;
        result
    }
}
