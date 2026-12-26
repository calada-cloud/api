DELETE FROM provisioning.pending_creations WHERE action = 'team.create';

ALTER TABLE provisioning.pending_creations
    DROP CONSTRAINT pending_creations_team_check,
    DROP CONSTRAINT pending_creations_action_check,
    ADD CONSTRAINT pending_creations_action_check
        CHECK (action IN ('project.create', 'service.create', 'service.restore')),
    ALTER COLUMN team_id SET NOT NULL,
    DROP COLUMN organization_id,
    DROP COLUMN new_team_id,
    DROP COLUMN new_team_name,
    DROP COLUMN owner_id;

DROP TRIGGER identifier_is_used ON directory.organizations;
DROP TRIGGER identifier_is_used ON directory.teams;
DROP TRIGGER identifier_is_used ON directory.projects;
DROP FUNCTION directory.record_identifier();
DROP TABLE directory.used_identifiers;
