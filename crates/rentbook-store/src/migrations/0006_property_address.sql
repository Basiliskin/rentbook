ALTER TABLE properties_property ADD COLUMN street TEXT NOT NULL DEFAULT '';
ALTER TABLE properties_property ADD COLUMN house_number TEXT;
ALTER TABLE properties_property ADD COLUMN city TEXT NOT NULL DEFAULT '';
ALTER TABLE properties_property ADD COLUMN postal_code TEXT;
ALTER TABLE properties_property ADD COLUMN country TEXT NOT NULL DEFAULT '';
ALTER TABLE properties_property ADD COLUMN needs_review INTEGER NOT NULL DEFAULT 0;

-- City and country are never guessed from the old free text: every migrated
-- address waits for the owner to complete it.
UPDATE properties_property
SET street = COALESCE(
        (SELECT line FROM properties_address_line
         WHERE property_id = properties_property.id
         ORDER BY position LIMIT 1),
        ''),
    needs_review = 1;

CREATE TABLE properties_preserved_address_line (
    property_id INTEGER NOT NULL REFERENCES properties_property(id),
    position INTEGER NOT NULL,
    line TEXT NOT NULL,
    PRIMARY KEY (property_id, position)
);

INSERT INTO properties_preserved_address_line (property_id, position, line)
SELECT property_id, line_number - 2, line
FROM (
    SELECT property_id, line,
           ROW_NUMBER() OVER (PARTITION BY property_id ORDER BY position) AS line_number
    FROM properties_address_line
)
WHERE line_number > 1;

DROP TABLE properties_address_line;
