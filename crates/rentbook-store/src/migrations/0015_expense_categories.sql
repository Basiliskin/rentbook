-- Names are unique ignoring case in core with Unicode folding; SQLite NOCASE folds only ASCII, so
-- there is deliberately no unique index on the name.
CREATE TABLE expenses_category (
    id INTEGER PRIMARY KEY,
    seed_key TEXT NULL,
    name TEXT NOT NULL
);

INSERT INTO expenses_category (id, seed_key, name) VALUES
    (1, 'REPAIR', 'Repair'),
    (2, 'INSURANCE', 'Insurance'),
    (3, 'PROPERTY_TAX', 'Property tax'),
    (4, 'BUILDING_FEES', 'Building fees'),
    (5, 'AGENT_FEES', 'Agent fees'),
    (6, 'ACCOUNTANT', 'Accountant'),
    (7, 'BANK_FEES', 'Bank fees'),
    (8, 'MORTGAGE_INTEREST', 'Mortgage interest'),
    (9, 'OTHER', 'Other');

-- No foreign key, as for vendor_id: recording and editing check the category in core.
ALTER TABLE expenses_expense ADD COLUMN category_id INTEGER NULL;

UPDATE expenses_expense
SET category_id = (SELECT id FROM expenses_category WHERE seed_key = expenses_expense.category);

ALTER TABLE expenses_expense DROP COLUMN category;
