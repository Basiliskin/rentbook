CREATE TABLE leasing_lease (
    id INTEGER PRIMARY KEY,
    unit_id INTEGER NOT NULL,
    term_start TEXT NOT NULL,
    term_end TEXT NOT NULL,
    due_day INTEGER NOT NULL,
    deposit_minor INTEGER NOT NULL,
    deposit_currency TEXT NOT NULL,
    status TEXT NOT NULL,
    end_reason TEXT,
    actual_end TEXT,
    renewed_from_id INTEGER
);

CREATE UNIQUE INDEX one_active_lease_per_unit ON leasing_lease(unit_id) WHERE status = 'ACTIVE';

CREATE INDEX leasing_lease_by_unit ON leasing_lease(unit_id);

CREATE TABLE leasing_lease_tenant (
    lease_id INTEGER NOT NULL REFERENCES leasing_lease(id),
    position INTEGER NOT NULL,
    tenant_id INTEGER NOT NULL,
    PRIMARY KEY (lease_id, position)
);

CREATE TABLE leasing_rent_schedule (
    lease_id INTEGER NOT NULL REFERENCES leasing_lease(id),
    effective_from TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    currency TEXT NOT NULL,
    PRIMARY KEY (lease_id, effective_from)
);
