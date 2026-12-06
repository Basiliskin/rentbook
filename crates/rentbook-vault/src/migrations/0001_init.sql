CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at TEXT
);

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
