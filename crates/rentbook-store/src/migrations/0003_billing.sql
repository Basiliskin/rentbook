CREATE TABLE billing_ledger (
    lease_id INTEGER PRIMARY KEY,
    currency TEXT NOT NULL
);

CREATE TABLE billing_entry (
    lease_id INTEGER NOT NULL REFERENCES billing_ledger(lease_id),
    entry_id INTEGER NOT NULL,
    type TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    currency TEXT NOT NULL,
    period TEXT,
    date TEXT NOT NULL,
    note TEXT,
    payer TEXT,
    reverses_entry_id INTEGER,
    PRIMARY KEY (lease_id, entry_id)
);

CREATE UNIQUE INDEX one_rent_charge_per_period
ON billing_entry(lease_id, period) WHERE type = 'RENT_CHARGE';

CREATE TABLE billing_allocation (
    lease_id INTEGER NOT NULL REFERENCES billing_ledger(lease_id),
    position INTEGER NOT NULL,
    kind TEXT NOT NULL,
    released_position INTEGER,
    credit_entry_id INTEGER NOT NULL,
    charge_entry_id INTEGER NOT NULL,
    amount_minor INTEGER NOT NULL,
    currency TEXT NOT NULL,
    PRIMARY KEY (lease_id, position)
);
