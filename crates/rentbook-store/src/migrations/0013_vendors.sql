-- Name uniqueness (INV-E2) is checked in core with Unicode case folding; SQLite NOCASE folds
-- only ASCII, so there is deliberately no unique index on the name.
CREATE TABLE expenses_vendor (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    phone TEXT NULL,
    email TEXT NULL,
    address TEXT NULL,
    business_number TEXT NULL,
    note TEXT NULL,
    hidden INTEGER NOT NULL DEFAULT 0
);

ALTER TABLE expenses_expense ADD COLUMN vendor_id INTEGER NULL;
