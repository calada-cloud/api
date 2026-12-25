ALTER TABLE audit.entries
    DROP CONSTRAINT entries_action_check,
    ADD CONSTRAINT entries_action_check CHECK (action IN (
        'service.create', 'service.restore', 'service.update', 'service.delete', 'service.recover',
        'access.grant', 'access.revoke',
        'project.create',
        'team.create', 'member.set', 'member.remove',
        'quota.update', 'rule.update'
    ));

-- now() is when the transaction started, before it waited for the others.
ALTER TABLE audit.entries ALTER COLUMN at SET DEFAULT clock_timestamp();
