ALTER TABLE audit.entries
    ADD COLUMN member_id TEXT,
    ADD COLUMN member_name TEXT,
    ADD CONSTRAINT entries_member_is_whole CHECK ((member_id IS NULL) = (member_name IS NULL));
