CREATE TABLE billing_deposit_entry (
    lease_id INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    amount_minor INTEGER,
    currency TEXT NOT NULL,
    date TEXT NOT NULL,
    reverses_entry_id INTEGER,
    PRIMARY KEY (lease_id, entry_id)
);
