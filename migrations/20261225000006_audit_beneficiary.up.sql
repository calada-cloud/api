ALTER TABLE audit.entries
    ADD COLUMN beneficiary_kind TEXT,
    ADD COLUMN beneficiary_id TEXT,
    ADD COLUMN beneficiary_name TEXT,
    ADD CONSTRAINT entries_beneficiary_is_whole
        CHECK (num_nulls(beneficiary_kind, beneficiary_id, beneficiary_name) IN (0, 3));
