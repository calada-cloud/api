CREATE TABLE quotas.organization_limits (
    organization_id TEXT PRIMARY KEY REFERENCES directory.organizations (id),
    cpu_millicores BIGINT NOT NULL CHECK (cpu_millicores >= 0),
    memory_mib BIGINT NOT NULL CHECK (memory_mib >= 0),
    storage_mib BIGINT NOT NULL CHECK (storage_mib >= 0)
);

INSERT INTO quotas.organization_limits (organization_id, cpu_millicores, memory_mib, storage_mib)
SELECT o.id, COALESCE(SUM(l.cpu_millicores), 0), COALESCE(SUM(l.memory_mib), 0),
       COALESCE(SUM(l.storage_mib), 0)
FROM directory.organizations o
LEFT JOIN directory.teams t ON t.organization_id = o.id
LEFT JOIN quotas.limits l ON l.team_id = t.id
GROUP BY o.id;
