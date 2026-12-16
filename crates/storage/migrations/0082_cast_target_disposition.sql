ALTER TABLE grimoria.magic_casts ADD COLUMN target_use_outcome text
    CHECK (target_use_outcome IN ('eligible', 'invalid', 'spent'));
