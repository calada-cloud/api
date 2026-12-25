ALTER TABLE audit.entries ALTER COLUMN at SET DEFAULT now();


-- NOT VALID: the entries already written with the other actions cannot be removed.
ALTER TABLE audit.entries
    DROP CONSTRAINT entries_action_check,
    ADD CONSTRAINT entries_action_check CHECK (action IN ('project.create', 'service.create')) NOT VALID;
