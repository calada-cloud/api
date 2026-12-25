ALTER TABLE provisioning.pending_creations
    DROP CONSTRAINT pending_creations_action_check,
    DROP CONSTRAINT pending_creations_check,
    ADD CONSTRAINT pending_creations_action_check
        CHECK (action IN ('project.create', 'service.create', 'service.restore')),
    ADD CONSTRAINT pending_creations_check
        CHECK ((action IN ('service.create', 'service.restore')) = (service_kind IS NOT NULL));
