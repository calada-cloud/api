CREATE SCHEMA audit;

CREATE TABLE audit.entries (
    id UUID PRIMARY KEY,
    at TIMESTAMPTZ NOT NULL DEFAULT now(),
    actor_id TEXT NOT NULL,
    actor_name TEXT NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('project.create', 'service.create')),
    outcome TEXT NOT NULL CHECK (outcome IN ('allowed', 'refused', 'failed')),
    team_id TEXT,
    team_name TEXT,
    project_id TEXT,
    project_name TEXT,
    service_kind TEXT,
    service_name TEXT,
    changes JSONB NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(changes) = 'array'),
    error JSONB CHECK (jsonb_typeof(error) = 'object'),
    CHECK ((outcome = 'allowed') = (error IS NULL)),
    CHECK ((team_id IS NULL) = (team_name IS NULL)),
    CHECK ((project_id IS NULL) = (project_name IS NULL)),
    CHECK ((service_kind IS NULL) = (service_name IS NULL))
);

CREATE FUNCTION audit.refuse_change() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'audit entries never change and are kept for one year';
END;
$$;

CREATE TRIGGER entries_never_change
BEFORE UPDATE OR TRUNCATE ON audit.entries
FOR EACH STATEMENT EXECUTE FUNCTION audit.refuse_change();

CREATE TRIGGER entries_are_kept_for_one_year
BEFORE DELETE ON audit.entries
FOR EACH ROW WHEN (OLD.at > now() - INTERVAL '1 year')
EXECUTE FUNCTION audit.refuse_change();
