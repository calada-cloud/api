ALTER TABLE directory.projects ADD COLUMN organization_id TEXT REFERENCES directory.organizations (id);
UPDATE directory.projects AS project
SET organization_id = team.organization_id
FROM directory.teams AS team
WHERE team.id = project.team_id;
ALTER TABLE directory.projects ALTER COLUMN organization_id SET NOT NULL;
CREATE INDEX projects_organization_id ON directory.projects (organization_id);

CREATE TABLE directory.project_people (
    project_id TEXT NOT NULL REFERENCES directory.projects (id),
    person_id TEXT NOT NULL REFERENCES directory.people (id),
    role TEXT NOT NULL CHECK (role IN ('owner', 'developer', 'viewer')),
    PRIMARY KEY (project_id, person_id)
);
CREATE INDEX project_people_person_id ON directory.project_people (person_id);

CREATE TABLE directory.project_teams (
    project_id TEXT NOT NULL REFERENCES directory.projects (id),
    team_id TEXT NOT NULL REFERENCES directory.teams (id),
    role TEXT NOT NULL CHECK (role IN ('owner', 'developer', 'viewer')),
    PRIMARY KEY (project_id, team_id)
);
CREATE INDEX project_teams_team_id ON directory.project_teams (team_id);

INSERT INTO directory.project_people (project_id, person_id, role)
SELECT p.id, m.person_id, m.role
FROM directory.projects p
JOIN directory.members m ON m.team_id = p.team_id;

-- The highest role of a person on a project, whether it is their own, the one of a team or the one that
-- comes with the organization.
CREATE FUNCTION directory.role_on(project TEXT, person TEXT) RETURNS TEXT
LANGUAGE sql STABLE PARALLEL SAFE
RETURN (
    SELECT found.role
    FROM (
        SELECT 'owner' AS role
        FROM directory.projects p
        JOIN directory.organization_members o ON o.organization_id = p.organization_id
        WHERE p.id = project AND o.person_id = person AND o.role = 'owner'
        UNION ALL
        SELECT p.role FROM directory.project_people p
        WHERE p.project_id = project AND p.person_id = person
        UNION ALL
        SELECT t.role FROM directory.project_teams t
        JOIN directory.members m ON m.team_id = t.team_id
        WHERE t.project_id = project AND m.person_id = person
    ) AS found
    ORDER BY array_position(ARRAY['owner', 'developer', 'viewer'], found.role)
    LIMIT 1
);

ALTER TABLE provisioning.pending_creations DROP CONSTRAINT pending_creations_team_check;
-- A team no longer has a first project: only the project of an interrupted creation remains.
UPDATE provisioning.pending_creations
SET action = 'project.create',
    changes = jsonb_build_array(
        jsonb_build_object('path', '/organization', 'before', NULL, 'after', organization_id),
        jsonb_build_object('path', '/name', 'before', NULL, 'after', project_name)
    )
WHERE action = 'team.create';
UPDATE provisioning.pending_creations AS creation
SET organization_id = team.organization_id
FROM directory.teams AS team
WHERE team.id = creation.team_id;
ALTER TABLE provisioning.pending_creations
    ALTER COLUMN organization_id SET NOT NULL,
    DROP COLUMN team_id,
    DROP COLUMN new_team_id,
    DROP COLUMN new_team_name,
    DROP COLUMN owner_id,
    DROP CONSTRAINT pending_creations_action_check,
    ADD CONSTRAINT pending_creations_action_check
        CHECK (action IN ('project.create', 'service.create', 'service.restore'));
CREATE INDEX pending_creations_organization_id ON provisioning.pending_creations (organization_id);

ALTER TABLE directory.projects DROP COLUMN team_id;
ALTER TABLE directory.members DROP COLUMN role;

ALTER TABLE audit.entries
    DROP CONSTRAINT entries_action_check,
    ADD CONSTRAINT entries_action_check CHECK (action IN (
        'service.create', 'service.restore', 'service.update', 'service.delete', 'service.recover',
        'access.grant', 'access.revoke',
        'project.create', 'project.delete', 'project_role.set', 'project_role.remove',
        'organization.create', 'organization.update', 'organization.delete',
        'organization_member.set', 'organization_member.remove', 'organization_quota.update',
        'team.create', 'team.delete', 'member.set', 'member.remove',
        'quota.update', 'rule.update'
    ));

CREATE OR REPLACE FUNCTION audit.has_words(entry audit.entries, words TEXT[]) RETURNS BOOLEAN
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN NOT EXISTS (
    SELECT 1 FROM unnest(words) AS word
    WHERE strpos(audit.plain(concat_ws(' ', entry.id::text, entry.actor_id, entry.actor_name, entry.action,
                                       audit.resource_id(entry), audit.resource_name(entry),
                                       entry.project_id, entry.project_name,
                                       entry.team_id, entry.team_name,
                                       entry.organization_id, entry.organization_name)),
                 audit.plain(word)) = 0
);

DROP FUNCTION audit.missed_filters;

-- The filters that the entry does not pass. An empty filter lets everything pass.
CREATE FUNCTION audit.missed_filters(
    entry audit.entries, words TEXT[], outcomes TEXT[], errors TEXT[], actions TEXT[],
    organizations TEXT[], projects TEXT[], teams TEXT[], actors TEXT[], resources TEXT[]
) RETURNS TEXT[]
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN array_remove(ARRAY[
    CASE WHEN cardinality(words) > 0 AND NOT audit.has_words(entry, words) THEN 'search' END,
    CASE WHEN cardinality(outcomes) > 0 AND entry.outcome <> ALL (outcomes) THEN 'outcome' END,
    CASE WHEN cardinality(errors) > 0 AND coalesce(entry.error->>'code', '') <> ALL (errors) THEN 'error' END,
    CASE WHEN cardinality(actions) > 0 AND entry.action <> ALL (actions) THEN 'action' END,
    CASE WHEN cardinality(organizations) > 0
        AND NOT audit.is_among(organizations, entry.organization_id, entry.organization_name) THEN 'organization' END,
    CASE WHEN cardinality(projects) > 0
        AND NOT audit.is_among(projects, entry.project_id, entry.project_name) THEN 'project' END,
    CASE WHEN cardinality(teams) > 0
        AND NOT audit.is_among(teams, entry.team_id, entry.team_name) THEN 'team' END,
    CASE WHEN cardinality(actors) > 0
        AND NOT audit.is_among(actors, entry.actor_id, entry.actor_name) THEN 'actor' END,
    CASE WHEN cardinality(resources) > 0
        AND NOT audit.is_among(resources, audit.resource_id(entry), audit.resource_name(entry)) THEN 'resource' END
], NULL);
