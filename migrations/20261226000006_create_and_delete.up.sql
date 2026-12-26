CREATE TABLE directory.used_identifiers (
    kind TEXT NOT NULL CHECK (kind IN ('organization', 'team', 'project')),
    id TEXT NOT NULL,
    PRIMARY KEY (kind, id)
);

INSERT INTO directory.used_identifiers (kind, id)
SELECT 'organization', id FROM directory.organizations
UNION ALL SELECT 'team', id FROM directory.teams
UNION ALL SELECT 'project', id FROM directory.projects;

CREATE FUNCTION directory.record_identifier() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    INSERT INTO directory.used_identifiers (kind, id) VALUES (TG_ARGV[0], NEW.id)
    ON CONFLICT (kind, id) DO NOTHING;
    RETURN NULL;
END;
$$;

CREATE TRIGGER identifier_is_used AFTER INSERT ON directory.organizations
FOR EACH ROW EXECUTE FUNCTION directory.record_identifier('organization');

CREATE TRIGGER identifier_is_used AFTER INSERT ON directory.teams
FOR EACH ROW EXECUTE FUNCTION directory.record_identifier('team');

CREATE TRIGGER identifier_is_used AFTER INSERT ON directory.projects
FOR EACH ROW EXECUTE FUNCTION directory.record_identifier('project');

ALTER TABLE provisioning.pending_creations
    ALTER COLUMN team_id DROP NOT NULL,
    ADD COLUMN organization_id TEXT REFERENCES directory.organizations (id),
    ADD COLUMN new_team_id TEXT UNIQUE CHECK (new_team_id ~ '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'),
    ADD COLUMN new_team_name TEXT,
    ADD COLUMN owner_id TEXT REFERENCES directory.people (id),
    DROP CONSTRAINT pending_creations_action_check,
    ADD CONSTRAINT pending_creations_action_check
        CHECK (action IN ('project.create', 'service.create', 'service.restore', 'team.create')),
    ADD CONSTRAINT pending_creations_team_check CHECK (
        CASE WHEN action = 'team.create'
            THEN team_id IS NULL AND num_nulls(organization_id, new_team_id, new_team_name, owner_id) = 0
            ELSE team_id IS NOT NULL AND num_nonnulls(organization_id, new_team_id, new_team_name, owner_id) = 0
        END
    );
