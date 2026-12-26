ALTER TABLE audit.entries
    ADD COLUMN organization_id TEXT,
    ADD COLUMN organization_name TEXT,
    ADD CONSTRAINT entries_organization_is_whole
        CHECK ((organization_id IS NULL) = (organization_name IS NULL));

ALTER TABLE audit.entries DISABLE TRIGGER entries_never_change;
UPDATE audit.entries AS entry
SET organization_id = organization.id, organization_name = organization.name
FROM directory.teams AS team
JOIN directory.organizations AS organization ON organization.id = team.organization_id
WHERE team.id = entry.team_id;
ALTER TABLE audit.entries ENABLE TRIGGER entries_never_change;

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
    ));

CREATE INDEX entries_by_organization ON audit.entries (organization_id, at, id);

CREATE OR REPLACE FUNCTION audit.resource_id(entry audit.entries) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN coalesce(entry.service_name, entry.project_id, entry.team_id, entry.organization_id);

CREATE OR REPLACE FUNCTION audit.resource_name(entry audit.entries) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN coalesce(entry.service_name, entry.project_name, entry.team_name, entry.organization_name);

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
