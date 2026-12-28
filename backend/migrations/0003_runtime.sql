ALTER TABLE users ALTER created_at TYPE timestamptz, ALTER updated_at TYPE timestamptz;
ALTER TABLE accounts ALTER created_at TYPE timestamptz, ALTER updated_at TYPE timestamptz,
    ALTER access_token_expires_at TYPE timestamptz, ALTER refresh_token_expires_at TYPE timestamptz;
ALTER TABLE sessions ALTER created_at TYPE timestamptz, ALTER updated_at TYPE timestamptz, ALTER expires_at TYPE timestamptz;
ALTER TABLE verifications ALTER created_at TYPE timestamptz, ALTER updated_at TYPE timestamptz, ALTER expires_at TYPE timestamptz;

CREATE SEQUENCE measurement_revision_seq AS bigint START 2;
CREATE SEQUENCE measurement_reading_id_seq AS bigint START 10000000;
CREATE TABLE measurement_versions (
    meter_id bigint NOT NULL REFERENCES merilna_mesta(id) ON DELETE CASCADE,
    version bigint NOT NULL,
    PRIMARY KEY (meter_id, version)
);
INSERT INTO measurement_versions (meter_id, version)
SELECT meter_id, influx_revision::bigint FROM measurement_publications;

CREATE TABLE measurement_ranges (
    meter_id bigint NOT NULL REFERENCES merilna_mesta(id) ON DELETE CASCADE,
    register text NOT NULL,
    first_time timestamp NOT NULL,
    last_time timestamp NOT NULL,
    PRIMARY KEY (meter_id, register)
);
