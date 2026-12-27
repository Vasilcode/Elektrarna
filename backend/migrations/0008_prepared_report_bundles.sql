CREATE TABLE prepared_report_bundle_lock (
    id TINYINT UNSIGNED NOT NULL PRIMARY KEY,
    CONSTRAINT chk_prepared_report_bundle_lock CHECK (id = 1)
) ENGINE=InnoDB;

INSERT INTO prepared_report_bundle_lock (id) VALUES (1);

CREATE TABLE prepared_report_bundles (
    bundle_id CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    meter_id INT UNSIGNED NOT NULL,
    requester_user_id VARCHAR(255) COLLATE utf8mb4_0900_as_cs DEFAULT NULL,
    profile ENUM('lite', 'pro') NOT NULL,
    expires_at DATETIME NOT NULL,
    payload LONGBLOB NOT NULL,
    payload_bytes INT UNSIGNED AS (OCTET_LENGTH(payload)) STORED,
    PRIMARY KEY (bundle_id),
    KEY idx_prepared_report_bundles_expires (expires_at),
    CONSTRAINT chk_prepared_report_bundle_size CHECK (payload_bytes BETWEEN 1 AND 16777216),
    CONSTRAINT fk_prepared_report_bundle_meter FOREIGN KEY (meter_id)
        REFERENCES merilna_mesta (id) ON DELETE CASCADE,
    CONSTRAINT fk_prepared_report_bundle_requester FOREIGN KEY (requester_user_id)
        REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_as_ci;
