CREATE TABLE grimoria.catalog_import_batches (
    owner_id uuid NOT NULL REFERENCES grimoria.accounts(id) ON DELETE CASCADE,
    id uuid NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT (statement_timestamp() + interval '24 hours'),
    install_report jsonb,
    PRIMARY KEY (owner_id, id)
);
CREATE INDEX catalog_import_batches_expiration ON grimoria.catalog_import_batches (expires_at);

CREATE TABLE grimoria.catalog_import_files (
    owner_id uuid NOT NULL,
    batch_id uuid NOT NULL,
    file_index integer NOT NULL CHECK (file_index >= 0),
    digest bytea NOT NULL CHECK (octet_length(digest) = 32),
    body bytea,
    report jsonb NOT NULL,
    dependencies jsonb NOT NULL,
    PRIMARY KEY (owner_id, batch_id, file_index),
    FOREIGN KEY (owner_id, batch_id) REFERENCES grimoria.catalog_import_batches(owner_id, id) ON DELETE CASCADE
);

-- Keep running progress visible from another connection while the batch row and
-- all catalog changes remain locked in the import transaction.
CREATE TABLE grimoria.catalog_import_progress (
    owner_id uuid NOT NULL,
    batch_id uuid NOT NULL,
    status text NOT NULL CHECK (status IN ('staged','validating','candidate','installing','installed','invalid')),
    completed integer NOT NULL CHECK (completed >= 0),
    total integer NOT NULL CHECK (total >= completed),
    PRIMARY KEY (owner_id, batch_id),
    FOREIGN KEY (owner_id, batch_id) REFERENCES grimoria.catalog_import_batches(owner_id, id) ON DELETE CASCADE
);
