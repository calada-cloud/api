CREATE SCHEMA provisioning;

CREATE TABLE provisioning.pending_creations (
    id UUID PRIMARY KEY,
    action TEXT NOT NULL CHECK (action IN ('project.create', 'service.create')),
    team_id TEXT NOT NULL REFERENCES directory.teams (id),
    project_id TEXT NOT NULL CHECK (project_id ~ '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'),
    project_name TEXT NOT NULL,
    service_kind TEXT CHECK (service_kind IN ('database')),
    service_name TEXT CHECK (service_name ~ '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'),
    cpu_millicores BIGINT NOT NULL DEFAULT 0 CHECK (cpu_millicores >= 0),
    memory_mib BIGINT NOT NULL DEFAULT 0 CHECK (memory_mib >= 0),
    storage_mib BIGINT NOT NULL DEFAULT 0 CHECK (storage_mib >= 0),
    actor_id TEXT NOT NULL,
    actor_name TEXT NOT NULL,
    changes JSONB NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(changes) = 'array'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((action = 'service.create') = (service_kind IS NOT NULL)),
    CHECK ((service_kind IS NULL) = (service_name IS NULL)),
    UNIQUE NULLS NOT DISTINCT (project_id, service_name)
);

CREATE INDEX pending_creations_team_id ON provisioning.pending_creations (team_id);
