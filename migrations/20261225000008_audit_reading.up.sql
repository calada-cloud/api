CREATE INDEX entries_by_time ON audit.entries (at, id);
CREATE INDEX entries_by_project ON audit.entries (project_id, at, id);

-- Without case and accents.
CREATE FUNCTION audit.plain(value TEXT) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN lower(regexp_replace(normalize(value, NFKD), U&'[\0300-\036F]', '', 'g') COLLATE "und-x-icu");

CREATE FUNCTION audit.is_among(wanted TEXT[], id TEXT, name TEXT) RETURNS BOOLEAN
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN EXISTS (
    SELECT 1 FROM unnest(wanted) AS value
    WHERE audit.plain(value) IN (audit.plain(id), audit.plain(name))
);

CREATE FUNCTION audit.resource_id(entry audit.entries) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN coalesce(entry.service_name, entry.project_id, entry.team_id);

CREATE FUNCTION audit.resource_name(entry audit.entries) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN coalesce(entry.service_name, entry.project_name, entry.team_name);

CREATE FUNCTION audit.has_words(entry audit.entries, words TEXT[]) RETURNS BOOLEAN
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN NOT EXISTS (
    SELECT 1 FROM unnest(words) AS word
    WHERE strpos(audit.plain(concat_ws(' ', entry.id::text, entry.actor_id, entry.actor_name, entry.action,
                                       audit.resource_id(entry), audit.resource_name(entry),
                                       entry.team_id, entry.team_name)),
                 audit.plain(word)) = 0
);

-- The filters that the entry does not pass. An empty filter lets everything pass.
CREATE FUNCTION audit.missed_filters(
    entry audit.entries, words TEXT[], outcomes TEXT[], errors TEXT[], actions TEXT[],
    teams TEXT[], actors TEXT[], resources TEXT[]
) RETURNS TEXT[]
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN array_remove(ARRAY[
    CASE WHEN cardinality(words) > 0 AND NOT audit.has_words(entry, words) THEN 'search' END,
    CASE WHEN cardinality(outcomes) > 0 AND entry.outcome <> ALL (outcomes) THEN 'outcome' END,
    CASE WHEN cardinality(errors) > 0 AND coalesce(entry.error->>'code', '') <> ALL (errors) THEN 'error' END,
    CASE WHEN cardinality(actions) > 0 AND entry.action <> ALL (actions) THEN 'action' END,
    CASE WHEN cardinality(teams) > 0
        AND NOT audit.is_among(teams, entry.team_id, entry.team_name) THEN 'team' END,
    CASE WHEN cardinality(actors) > 0
        AND NOT audit.is_among(actors, entry.actor_id, entry.actor_name) THEN 'actor' END,
    CASE WHEN cardinality(resources) > 0
        AND NOT audit.is_among(resources, audit.resource_id(entry), audit.resource_name(entry)) THEN 'resource' END
], NULL);
