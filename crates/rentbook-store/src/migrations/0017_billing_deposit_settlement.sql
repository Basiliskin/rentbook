ALTER TABLE billing_deposit_entry ADD COLUMN deduction_kind TEXT NULL;
ALTER TABLE billing_deposit_entry ADD COLUMN note TEXT NULL;
ALTER TABLE billing_deposit_entry ADD COLUMN ledger_entry_id INTEGER NULL;

-- Deposit entry ids restart at 1 for every lease, so evidence names the lease and the entry.
CREATE TABLE billing_deduction_evidence (
    lease_id INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    PRIMARY KEY (lease_id, entry_id, document_id)
);

CREATE INDEX billing_deduction_evidence_by_document ON billing_deduction_evidence (document_id);
