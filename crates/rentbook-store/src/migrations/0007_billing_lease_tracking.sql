CREATE TABLE billing_lease_tracking (
    lease_id INTEGER PRIMARY KEY,
    state TEXT NOT NULL CHECK (state IN ('HELD', 'PENDING')),
    tracking_start TEXT,
    opening_minor INTEGER,
    opening_currency TEXT
);

INSERT INTO billing_lease_tracking (lease_id, state)
SELECT id, 'HELD' FROM leasing_lease;
