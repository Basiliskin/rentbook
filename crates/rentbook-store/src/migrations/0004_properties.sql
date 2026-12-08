CREATE TABLE properties_property (
    id INTEGER PRIMARY KEY
);

CREATE TABLE properties_address_line (
    property_id INTEGER NOT NULL REFERENCES properties_property(id),
    position INTEGER NOT NULL,
    line TEXT NOT NULL,
    PRIMARY KEY (property_id, position)
);

CREATE TABLE properties_unit (
    id INTEGER PRIMARY KEY,
    property_id INTEGER NOT NULL REFERENCES properties_property(id),
    position INTEGER NOT NULL,
    label TEXT NOT NULL,
    beds INTEGER,
    baths INTEGER,
    area_sqm INTEGER,
    notes TEXT,
    UNIQUE (property_id, label),
    UNIQUE (property_id, position)
);
