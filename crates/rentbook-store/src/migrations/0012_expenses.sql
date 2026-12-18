CREATE TABLE expenses_expense (
    id INTEGER PRIMARY KEY,
    property_id INTEGER NULL,
    unit_id INTEGER NULL,
    category TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    currency TEXT NOT NULL,
    paid_on TEXT NOT NULL,
    note TEXT NULL
);

CREATE INDEX expenses_expense_by_paid_on ON expenses_expense (paid_on);
