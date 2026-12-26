ALTER TABLE directory.people ADD COLUMN signed_in_at TIMESTAMPTZ;

CREATE FUNCTION directory.plain(value TEXT) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN lower(regexp_replace(normalize(value, NFKD), U&'[\0300-\036F]', '', 'g') COLLATE "und-x-icu");
