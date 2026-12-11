CREATE TABLE documents_document (
    id INTEGER PRIMARY KEY,
    blob_address TEXT NOT NULL CHECK (length(blob_address) = 64),
    size INTEGER NOT NULL,
    mime TEXT NOT NULL,
    original_name TEXT NOT NULL,
    added_at TEXT NOT NULL,
    viewable_kind TEXT NULL
);

CREATE TABLE documents_link (
    document_id INTEGER NOT NULL,
    entity_kind TEXT NOT NULL,
    entity_id INTEGER NOT NULL
);

CREATE INDEX documents_link_by_entity ON documents_link (entity_kind, entity_id);
CREATE INDEX documents_link_by_document ON documents_link (document_id);
CREATE INDEX documents_document_by_blob ON documents_document (blob_address);
