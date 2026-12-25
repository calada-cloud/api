CREATE SCHEMA quotas;

CREATE TABLE quotas.limits (
    team_id TEXT PRIMARY KEY REFERENCES directory.teams (id),
    cpu_millicores BIGINT NOT NULL CHECK (cpu_millicores >= 0),
    memory_mib BIGINT NOT NULL CHECK (memory_mib >= 0),
    storage_mib BIGINT NOT NULL CHECK (storage_mib >= 0)
);

CREATE TABLE quotas.rules (
    team_id TEXT NOT NULL REFERENCES directory.teams (id),
    service_kind TEXT NOT NULL CHECK (service_kind IN ('database')),
    mode TEXT NOT NULL CHECK (mode IN ('free', 'limited')),
    maximum_resource TEXT NOT NULL CHECK (maximum_resource IN ('cpu', 'memory', 'storage')),
    maximum_amount BIGINT NOT NULL CHECK (maximum_amount > 0),
    PRIMARY KEY (team_id, service_kind)
);
