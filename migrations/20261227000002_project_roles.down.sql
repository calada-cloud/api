ALTER TABLE directory.members
    ADD COLUMN role TEXT NOT NULL DEFAULT 'viewer' CHECK (role IN ('owner', 'developer', 'viewer'));
ALTER TABLE directory.members ALTER COLUMN role DROP DEFAULT;

-- A project belongs to a team again: each one gets its own, with everybody who has a role on it.
CREATE TEMP TABLE project_team ON COMMIT DROP AS
SELECT p.id AS project_id,
       CASE WHEN EXISTS (SELECT 1 FROM directory.teams t WHERE t.id = p.id)
           THEN 'p-' || md5(p.id) ELSE p.id END AS team_id
FROM directory.projects p;

INSERT INTO directory.teams (id, organization_id, name)
SELECT t.team_id, p.organization_id, p.name
FROM project_team t
JOIN directory.projects p ON p.id = t.project_id;

INSERT INTO directory.members (team_id, person_id, role)
SELECT t.team_id, person.id, directory.role_on(t.project_id, person.id)
FROM project_team t
CROSS JOIN directory.people person
WHERE EXISTS (SELECT 1 FROM directory.project_people p
              WHERE p.project_id = t.project_id AND p.person_id = person.id)
   OR EXISTS (SELECT 1 FROM directory.project_teams p JOIN directory.members m ON m.team_id = p.team_id
              WHERE p.project_id = t.project_id AND m.person_id = person.id);

ALTER TABLE directory.projects ADD COLUMN team_id TEXT REFERENCES directory.teams (id);
UPDATE directory.projects AS project
SET team_id = t.team_id
FROM project_team t
WHERE t.project_id = project.id;
ALTER TABLE directory.projects ALTER COLUMN team_id SET NOT NULL;
CREATE INDEX projects_team_id ON directory.projects (team_id);

-- A project that is being created has no team to go to.
DELETE FROM provisioning.pending_creations WHERE action = 'project.create';
ALTER TABLE provisioning.pending_creations
    ADD COLUMN team_id TEXT REFERENCES directory.teams (id),
    ADD COLUMN new_team_id TEXT UNIQUE CHECK (new_team_id ~ '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'),
    ADD COLUMN new_team_name TEXT,
    ADD COLUMN owner_id TEXT REFERENCES directory.people (id),
    ALTER COLUMN organization_id DROP NOT NULL,
    DROP CONSTRAINT pending_creations_action_check,
    ADD CONSTRAINT pending_creations_action_check
        CHECK (action IN ('project.create', 'service.create', 'service.restore', 'team.create'));
DROP INDEX provisioning.pending_creations_organization_id;
UPDATE provisioning.pending_creations AS creation
SET team_id = t.team_id, organization_id = NULL
FROM project_team t
WHERE t.project_id = creation.project_id;
ALTER TABLE provisioning.pending_creations
    ADD CONSTRAINT pending_creations_team_check CHECK (
        CASE WHEN action = 'team.create'
            THEN team_id IS NULL AND num_nulls(organization_id, new_team_id, new_team_name, owner_id) = 0
            ELSE team_id IS NOT NULL AND num_nonnulls(organization_id, new_team_id, new_team_name, owner_id) = 0
        END
    );
CREATE INDEX pending_creations_team_id ON provisioning.pending_creations (team_id);

DROP FUNCTION directory.role_on;
DROP TABLE directory.project_teams;
DROP TABLE directory.project_people;
ALTER TABLE directory.projects DROP COLUMN organization_id;

-- NOT VALID: the entries already written with the other actions cannot be removed.
ALTER TABLE audit.entries
    DROP CONSTRAINT entries_action_check,
    ADD CONSTRAINT entries_action_check CHECK (action IN (
        'service.create', 'service.restore', 'service.update', 'service.delete', 'service.recover',
        'access.grant', 'access.revoke',
        'project.create',
        'organization.create', 'organization.update', 'organization.delete',
        'organization_member.set', 'organization_member.remove', 'organization_quota.update',
        'team.create', 'team.delete', 'member.set', 'member.remove',
        'quota.update', 'rule.update'
    )) NOT VALID;

CREATE OR REPLACE FUNCTION audit.has_words(entry audit.entries, words TEXT[]) RETURNS BOOLEAN
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN NOT EXISTS (
    SELECT 1 FROM unnest(words) AS word
    WHERE strpos(audit.plain(concat_ws(' ', entry.id::text, entry.actor_id, entry.actor_name, entry.action,
                                       audit.resource_id(entry), audit.resource_name(entry),
                                       entry.team_id, entry.team_name,
                                       entry.organization_id, entry.organization_name)),
                 audit.plain(word)) = 0
);

DROP FUNCTION audit.missed_filters;

-- The filters that the entry does not pass. An empty filter lets everything pass.
CREATE FUNCTION audit.missed_filters(
    entry audit.entries, words TEXT[], outcomes TEXT[], errors TEXT[], actions TEXT[],
    organizations TEXT[], teams TEXT[], actors TEXT[], resources TEXT[]
) RETURNS TEXT[]
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN array_remove(ARRAY[
    CASE WHEN cardinality(words) > 0 AND NOT audit.has_words(entry, words) THEN 'search' END,
    CASE WHEN cardinality(outcomes) > 0 AND entry.outcome <> ALL (outcomes) THEN 'outcome' END,
    CASE WHEN cardinality(errors) > 0 AND coalesce(entry.error->>'code', '') <> ALL (errors) THEN 'error' END,
    CASE WHEN cardinality(actions) > 0 AND entry.action <> ALL (actions) THEN 'action' END,
    CASE WHEN cardinality(organizations) > 0
        AND NOT audit.is_among(organizations, entry.organization_id, entry.organization_name) THEN 'organization' END,
    CASE WHEN cardinality(teams) > 0
        AND NOT audit.is_among(teams, entry.team_id, entry.team_name) THEN 'team' END,
    CASE WHEN cardinality(actors) > 0
        AND NOT audit.is_among(actors, entry.actor_id, entry.actor_name) THEN 'actor' END,
    CASE WHEN cardinality(resources) > 0
        AND NOT audit.is_among(resources, audit.resource_id(entry), audit.resource_name(entry)) THEN 'resource' END
], NULL);
