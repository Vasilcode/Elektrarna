CREATE TABLE IF NOT EXISTS measurement_publications (
    meter_id bigint PRIMARY KEY REFERENCES merilna_mesta(id) ON DELETE CASCADE,
    source_revision uuid NOT NULL,
    influx_revision text NOT NULL CHECK (influx_revision ~ '^[1-9][0-9]*$'),
    verified_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP
);
