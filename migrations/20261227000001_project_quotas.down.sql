CREATE TEMP TABLE project_limits ON COMMIT DROP AS SELECT * FROM quotas.limits;
CREATE TEMP TABLE project_rules ON COMMIT DROP AS SELECT * FROM quotas.rules;
DROP TABLE quotas.limits;
DROP TABLE quotas.rules;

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

INSERT INTO quotas.limits (team_id, cpu_millicores, memory_mib, storage_mib)
SELECT t.id, COALESCE(SUM(l.cpu_millicores), 0), COALESCE(SUM(l.memory_mib), 0),
       COALESCE(SUM(l.storage_mib), 0)
FROM directory.teams t
LEFT JOIN directory.projects p ON p.team_id = t.id
LEFT JOIN project_limits l ON l.project_id = p.id
GROUP BY t.id;

INSERT INTO quotas.rules (team_id, service_kind, mode, maximum_resource, maximum_amount)
SELECT DISTINCT ON (p.team_id, r.service_kind)
       p.team_id, r.service_kind, r.mode, r.maximum_resource, r.maximum_amount
FROM project_rules r
JOIN directory.projects p ON p.id = r.project_id
ORDER BY p.team_id, r.service_kind, p.uid;
