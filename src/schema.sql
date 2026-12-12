CREATE TABLE IF NOT EXISTS revisions (
 id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL, name TEXT NOT NULL,
 status TEXT NOT NULL, previous INTEGER REFERENCES revisions(id), body TEXT NOT NULL,
 source TEXT NOT NULL, created INTEGER DEFAULT(unixepoch())
);
CREATE TABLE IF NOT EXISTS heads (
 scope TEXT NOT NULL,name TEXT NOT NULL,rev INTEGER NOT NULL REFERENCES revisions(id),
 PRIMARY KEY(scope,name)
);
CREATE TABLE IF NOT EXISTS runs (
 id INTEGER PRIMARY KEY, scope TEXT NOT NULL,rev INTEGER, outcome TEXT NOT NULL,
 micros INTEGER NOT NULL, created INTEGER DEFAULT(unixepoch())
);
CREATE INDEX IF NOT EXISTS runs_scope ON runs(scope,rev);
CREATE INDEX IF NOT EXISTS revision_scope ON revisions(scope,id);
CREATE VIRTUAL TABLE IF NOT EXISTS knowledge USING fts5(scope UNINDEXED,name,body);
PRAGMA user_version=1;
