CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS works (
    id TEXT PRIMARY KEY NOT NULL,
    source_kind TEXT NOT NULL,
    title TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS legal_versions (
    id TEXT PRIMARY KEY NOT NULL,
    work_id TEXT NOT NULL REFERENCES works(id),
    source_id TEXT NOT NULL,
    external_version_id TEXT,
    identity_key TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    authority_status TEXT NOT NULL,
    effective_from TEXT,
    effective_to TEXT,
    jurisdiction TEXT,
    tags TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS objects (
    hash TEXT PRIMARY KEY NOT NULL,
    size INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS representations (
    id TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES legal_versions(id),
    format TEXT NOT NULL,
    object_hash TEXT NOT NULL REFERENCES objects(hash),
    source_url TEXT,
    imported_at INTEGER NOT NULL,
    UNIQUE(version_id, format, object_hash)
);

CREATE TABLE IF NOT EXISTS source_conflicts (
    version_id TEXT NOT NULL REFERENCES legal_versions(id),
    existing_representation_id TEXT NOT NULL REFERENCES representations(id),
    conflicting_representation_id TEXT NOT NULL REFERENCES representations(id),
    detected_at INTEGER NOT NULL,
    PRIMARY KEY(version_id, existing_representation_id, conflicting_representation_id)
);

CREATE TABLE IF NOT EXISTS legal_units (
    id TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES legal_versions(id),
    unit_key TEXT NOT NULL,
    parent_id TEXT REFERENCES legal_units(id),
    ordinal INTEGER NOT NULL,
    title TEXT NOT NULL,
    UNIQUE(version_id, unit_key)
);

CREATE TABLE IF NOT EXISTS block_revisions (
    id TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES legal_versions(id),
    legal_unit_id TEXT REFERENCES legal_units(id),
    ordinal INTEGER NOT NULL,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    parser_version TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(version_id, ordinal, parser_version)
);

CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS note_revisions (
    id TEXT PRIMARY KEY NOT NULL,
    note_id TEXT NOT NULL REFERENCES notes(id),
    body TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS note_anchors (
    note_id TEXT PRIMARY KEY NOT NULL REFERENCES notes(id),
    version_id TEXT REFERENCES legal_versions(id),
    legal_unit_id TEXT REFERENCES legal_units(id),
    work_id TEXT REFERENCES works(id),
    quote TEXT,
    status TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tombstones (
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    deleted_at INTEGER NOT NULL,
    reason TEXT,
    PRIMARY KEY(entity_type, entity_id)
);

CREATE TABLE IF NOT EXISTS index_generations (
    id TEXT PRIMARY KEY NOT NULL,
    status TEXT NOT NULL,
    library_revision INTEGER NOT NULL,
    embedding_fingerprint TEXT NOT NULL,
    tokenizer_fingerprint TEXT NOT NULL,
    rrf_config TEXT NOT NULL,
    lance_table TEXT NOT NULL,
    lance_version INTEGER,
    created_at INTEGER NOT NULL,
    verified_at INTEGER,
    activated_at INTEGER,
    retired_at INTEGER,
    expected_items INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE UNIQUE INDEX IF NOT EXISTS one_active_generation
ON index_generations((1))
WHERE status = 'active';

CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS generation_leases (
    id TEXT PRIMARY KEY NOT NULL,
    generation_id TEXT NOT NULL REFERENCES index_generations(id),
    owner TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);

