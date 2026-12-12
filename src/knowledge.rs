//! Project notes and Markdown skills. Only current, reviewed revisions can match.
use crate::engine::{Error, Project, Result, Revision, head, require, string};
use crate::{fuzzy, guard};
use rusqlite::{OptionalExtension as _, params};
use serde_json::{Value, json};

pub(crate) fn key(s: &str) -> bool {
    (1..=96).contains(&s.len())
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub(crate) fn validate(kind: &str, name: &str, content: &str) -> Result<()> {
    require(
        matches!(
            kind,
            "skill"
                | "preference"
                | "fact"
                | "project"
                | "environment"
                | "correction"
                | "failure"
                | "soul"
        ),
        "unknown knowledge kind",
    )?;
    require(key(name), "invalid name")?;
    require(
        !content.trim().is_empty()
            && content.len() <= 8192
            && !content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
        "expected up to 8 KiB of Markdown",
    )?;
    let lower = content.to_lowercase();
    require(
        ![
            "password=",
            "password:",
            "api_key",
            "api-key",
            "secret=",
            "token=",
            "bearer ",
            "ghp_",
            "github_pat_",
            "private key",
            "sk-",
            "akia",
        ]
        .iter()
        .any(|secret| lower.contains(secret))
            && guard::blocked(content, guard::Scope::Strict).is_empty(),
        "sensitive or untrusted content",
    )
}

pub(crate) fn revision(v: &Value) -> Result<i64> {
    v.get("revision")
        .and_then(Value::as_i64)
        .ok_or(Error::Invalid("supply revision"))
}

impl Project<'_> {
    pub(crate) fn current(&self, id: i64) -> Result<(String, Revision)> {
        let name: String = self
            .db
            .query_row(
                "SELECT name FROM heads WHERE scope=? AND rev=?",
                params![self.scope, id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Invalid("revision is not current"))?;
        let r = head(self.db, self.scope, &name)?.ok_or(Error::Invalid("missing record"))?;
        Ok((name, r))
    }

    pub(crate) fn note(&self, v: &Value) -> Result<Value> {
        let kind = string(v, "kind")?;
        let leaf = string(v, "name")?;
        let content = string(v, "content")?;
        validate(kind, leaf, content)?;
        let name = format!("{kind}/{leaf}");
        let old = head(self.db, self.scope, &name)?;
        let ttl = v
            .get("ttl")
            .map_or(Some(0), Value::as_i64)
            .filter(|t| (0..=31_536_000).contains(t))
            .ok_or(Error::Invalid("invalid lifetime"))?;
        let now: i64 = self.db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
        let expires = if ttl == 0 { 0 } else { now.saturating_add(ttl) };
        let pinned = v.get("pinned") == Some(&json!(true));
        let mut body = json!({"kind":kind,"content":content,"expires":expires,"pinned":pinned,"confidence":"user"});
        if let Some(dep) = v.get("dependency") {
            let id = dep
                .as_i64()
                .ok_or(Error::Invalid("expected dependency revision"))?;
            let (other, record) = self.current(id)?;
            require(
                other != name && record.status == "active" && other.starts_with("count-"),
                "expected active action",
            )?;
            crate::util::put(&mut body, "dependency", dep.clone());
        }
        if let Some(r) = old {
            if r.body == body && r.status == "active" {
                return Ok(json!({"name":name,"status":"active","revision":r.id}));
            }
            require(revision(v)? == r.id, "record conflict")?;
        } else {
            require(v.get("revision").is_none(), "record conflict")?;
        }
        let id = self.publish(&name, "active", &body, "local")?;
        Ok(json!({"name":name,"status":"active","revision":id}))
    }

    pub(crate) fn review(&self, v: &Value) -> Result<Value> {
        let (name, r) = self.current(revision(v)?)?;
        if r.body.get("op").is_some() {
            require(
                r.status == "active" || r.status == "optimized",
                "two distinct verified observations required",
            )?;
            return Ok(json!({"name":name,"status":r.status,"revision":r.id,"verified":true}));
        }
        require(r.status == "staged", "expected staged knowledge")?;
        let id = self.publish(&name, "active", &r.body, "review")?;
        Ok(json!({"name":name,"status":"active","revision":id}))
    }

    pub(crate) fn search(&self, v: &Value, op: &str) -> Result<Value> {
        let query = v.get("text").and_then(Value::as_str).unwrap_or_default();
        require(query.len() <= 256, "shorten search")?;
        let terms = fuzzy::plain(query);
        let pattern = terms
            .split_whitespace()
            .take(8)
            .map(|term| format!("\"{term}\"*"))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut hits = self.hits(op, &pattern, query)?;
        if hits.is_empty() && !terms.is_empty() {
            hits = self.hits(op, "", query)?;
            hits.retain(|v| {
                v.get("name")
                    .and_then(Value::as_str)
                    .and_then(|n| n.split_once('/'))
                    .is_some_and(|(_, leaf)| fuzzy::apart(&terms, leaf).is_some())
            });
        }
        hits.truncate(8);
        Ok(json!({(op):hits}))
    }

    fn hits(&self, op: &str, pattern: &str, query: &str) -> Result<Vec<Value>> {
        let condition = if pattern.is_empty() {
            "ORDER BY exact DESC,r.id DESC LIMIT 128"
        } else {
            "AND knowledge MATCH ?4 ORDER BY exact DESC,rank,r.id DESC LIMIT 32"
        };
        let sql=format!("SELECT h.name,r.id,json_extract(r.body,'$.content'),json_extract(r.body,'$.kind'),
          h.name=?3 OR substr(h.name,instr(h.name,'/')+1)=?3 AS exact FROM heads h
          JOIN revisions r ON r.id=h.rev JOIN knowledge ON knowledge.rowid=r.id
          WHERE h.scope=?1 AND (h.name LIKE 'skill/%')=?2 AND r.status='active'
          AND (coalesce(json_extract(r.body,'$.expires'),0)=0 OR json_extract(r.body,'$.expires')>unixepoch())
          AND (json_extract(r.body,'$.dependency') IS NULL OR EXISTS
            (SELECT 1 FROM heads d WHERE d.scope=h.scope AND d.rev=json_extract(r.body,'$.dependency'))) {condition}");
        let mut stmt = self.db.prepare(&sql)?;
        let skills = op == "skills";
        let args = if pattern.is_empty() {
            params![self.scope, skills, query]
        } else {
            params![self.scope, skills, query, pattern]
        };
        let rows = stmt.query_map(args, |r| {
            Ok(
                json!({"name":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,
            "content":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?}),
            )
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
