CREATE SCHEMA platform;

CREATE TABLE platform.memory_history (
    at TIMESTAMPTZ PRIMARY KEY,
    used_mib BIGINT NOT NULL CHECK (used_mib >= 0)
);
