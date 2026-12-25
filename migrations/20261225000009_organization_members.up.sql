CREATE TABLE directory.organization_members (
    organization_id TEXT NOT NULL REFERENCES directory.organizations (id),
    person_id TEXT NOT NULL REFERENCES directory.people (id),
    role TEXT NOT NULL CHECK (role IN ('owner', 'member')),
    PRIMARY KEY (organization_id, person_id)
);

CREATE INDEX organization_members_person_id ON directory.organization_members (person_id);

INSERT INTO directory.organization_members (organization_id, person_id, role)
SELECT DISTINCT t.organization_id, m.person_id, 'member'
FROM directory.members m
JOIN directory.teams t ON t.id = m.team_id;
