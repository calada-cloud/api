CREATE TEMP TABLE team_limits ON COMMIT DROP AS SELECT * FROM quotas.limits;
CREATE TEMP TABLE team_rules ON COMMIT DROP AS SELECT * FROM quotas.rules;
DROP TABLE quotas.limits;
DROP TABLE quotas.rules;

CREATE TABLE quotas.limits (
    project_id TEXT PRIMARY KEY REFERENCES directory.projects (id),
    cpu_millicores BIGINT NOT NULL CHECK (cpu_millicores >= 0),
    memory_mib BIGINT NOT NULL CHECK (memory_mib >= 0),
    storage_mib BIGINT NOT NULL CHECK (storage_mib >= 0)
);

CREATE TABLE quotas.rules (
    project_id TEXT NOT NULL REFERENCES directory.projects (id),
    service_kind TEXT NOT NULL CHECK (service_kind IN ('database')),
    mode TEXT NOT NULL CHECK (mode IN ('free', 'limited')),
    maximum_resource TEXT NOT NULL CHECK (maximum_resource IN ('cpu', 'memory', 'storage')),
    maximum_amount BIGINT NOT NULL CHECK (maximum_amount > 0),
    PRIMARY KEY (project_id, service_kind)
);

-- What each project uses is only known by Kubernetes: the projects of a team get equal shares, and
-- the oldest one also gets what does not divide.
WITH shares AS (
    SELECT p.id, l.cpu_millicores, l.memory_mib, l.storage_mib,
           count(*) OVER (PARTITION BY p.team_id) AS projects,
           row_number() OVER (PARTITION BY p.team_id ORDER BY p.uid) AS position
    FROM directory.projects p
    JOIN team_limits l ON l.team_id = p.team_id
)
INSERT INTO quotas.limits (project_id, cpu_millicores, memory_mib, storage_mib)
SELECT id,
       cpu_millicores / projects + CASE WHEN position = 1 THEN cpu_millicores % projects ELSE 0 END,
       memory_mib / projects + CASE WHEN position = 1 THEN memory_mib % projects ELSE 0 END,
       storage_mib / projects + CASE WHEN position = 1 THEN storage_mib % projects ELSE 0 END
FROM shares;

INSERT INTO quotas.rules (project_id, service_kind, mode, maximum_resource, maximum_amount)
SELECT p.id, r.service_kind, r.mode, r.maximum_resource, r.maximum_amount
FROM directory.projects p
JOIN team_rules r ON r.team_id = p.team_id;
