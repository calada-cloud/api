CREATE SCHEMA directory;

CREATE TABLE directory.people (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 253),
    name TEXT NOT NULL
);

CREATE TABLE directory.organizations (
    id TEXT PRIMARY KEY CHECK (id ~ '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'),
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100)
);

CREATE TABLE directory.teams (
    id TEXT PRIMARY KEY CHECK (id ~ '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'),
    organization_id TEXT NOT NULL REFERENCES directory.organizations (id),
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100)
);

CREATE TABLE directory.members (
    team_id TEXT NOT NULL REFERENCES directory.teams (id),
    person_id TEXT NOT NULL REFERENCES directory.people (id),
    role TEXT NOT NULL CHECK (role IN ('owner', 'developer', 'viewer')),
    PRIMARY KEY (team_id, person_id)
);

CREATE INDEX members_person_id ON directory.members (person_id);

CREATE TABLE directory.projects (
    id TEXT PRIMARY KEY CHECK (id ~ '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'),
    uid UUID NOT NULL UNIQUE,
    team_id TEXT NOT NULL REFERENCES directory.teams (id),
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX projects_team_id ON directory.projects (team_id);
