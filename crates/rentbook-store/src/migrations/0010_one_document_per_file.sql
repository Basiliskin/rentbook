-- Earlier versions stored a new document each time a file was uploaded to a record. Keep the
-- oldest one per file, give it every link of its copies, and refuse a second one from now on.
CREATE TABLE documents_merge AS
SELECT copy_id, kept_id
FROM (
    SELECT id AS copy_id,
           FIRST_VALUE(id) OVER (PARTITION BY blob_address ORDER BY added_at, id) AS kept_id
    FROM documents_document
)
WHERE copy_id <> kept_id;

INSERT INTO documents_link (document_id, entity_kind, entity_id)
SELECT DISTINCT merged.kept_id, link.entity_kind, link.entity_id
FROM documents_merge AS merged
JOIN documents_link AS link ON link.document_id = merged.copy_id
WHERE NOT EXISTS (
    SELECT 1 FROM documents_link AS kept
    WHERE kept.document_id = merged.kept_id
      AND kept.entity_kind = link.entity_kind
      AND kept.entity_id = link.entity_id
)
ORDER BY merged.kept_id, link.entity_kind, link.entity_id;

DELETE FROM documents_link WHERE document_id IN (SELECT copy_id FROM documents_merge);
DELETE FROM documents_document WHERE id IN (SELECT copy_id FROM documents_merge);
DROP TABLE documents_merge;

DROP INDEX documents_document_by_blob;
CREATE UNIQUE INDEX documents_one_document_per_blob ON documents_document (blob_address);
