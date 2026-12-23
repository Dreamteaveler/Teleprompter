-- Keep long rich text (including embedded images) off the hot metadata pages.
CREATE TABLE IF NOT EXISTS folders(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    parent INTEGER REFERENCES folders(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS folder_parent ON folders(parent);
CREATE TABLE IF NOT EXISTS docs(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    preview TEXT NOT NULL,
    words INTEGER NOT NULL,
    folder INTEGER REFERENCES folders(id) ON DELETE SET NULL,
    created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    opened TEXT,
    starred INTEGER NOT NULL DEFAULT 0,
    progress REAL NOT NULL DEFAULT 0,
    deleted INTEGER NOT NULL DEFAULT 0,
    revision INTEGER NOT NULL DEFAULT 1,
    source TEXT,
    trash_path TEXT
);
CREATE INDEX IF NOT EXISTS by_folder ON docs(folder,deleted,updated DESC,id DESC);
CREATE INDEX IF NOT EXISTS by_updated ON docs(deleted,updated DESC,id DESC);
CREATE INDEX IF NOT EXISTS by_opened ON docs(deleted,opened DESC,id DESC) WHERE opened IS NOT NULL;
CREATE INDEX IF NOT EXISTS by_starred ON docs(deleted,starred,updated DESC,id DESC);
CREATE INDEX IF NOT EXISTS by_title ON docs(deleted,title COLLATE NOCASE,id DESC);
CREATE INDEX IF NOT EXISTS by_words ON docs(deleted,words DESC,id DESC);
CREATE INDEX IF NOT EXISTS by_created ON docs(deleted,created DESC,id DESC);
CREATE INDEX IF NOT EXISTS by_source ON docs(source) WHERE source IS NOT NULL;
CREATE TABLE IF NOT EXISTS bodies(
    id INTEGER PRIMARY KEY REFERENCES docs(id) ON DELETE CASCADE,
    html TEXT NOT NULL
);
-- Keep positions but no duplicate full copy of the body. Whitespace-delimited
-- scalar tokens allow one-character and two-character CJK phrase searches.
CREATE VIRTUAL TABLE IF NOT EXISTS terms USING fts5(
    tokens, content='', contentless_delete=1, tokenize='ascii'
);
CREATE TABLE IF NOT EXISTS preferences(
    key TEXT PRIMARY KEY, value TEXT NOT NULL
);
PRAGMA user_version = 2;
