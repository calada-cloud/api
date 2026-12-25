-- NOT VALID: restores may still be pending.
ALTER TABLE provisioning.pending_creations
    DROP CONSTRAINT pending_creations_action_check,
    DROP CONSTRAINT pending_creations_check,
    ADD CONSTRAINT pending_creations_action_check
        CHECK (action IN ('project.create', 'service.create')) NOT VALID,
    ADD CONSTRAINT pending_creations_check
        CHECK ((action = 'service.create') = (service_kind IS NOT NULL)) NOT VALID;
