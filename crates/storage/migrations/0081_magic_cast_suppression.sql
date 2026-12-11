-- The DM's accepted position at release can differ from the position when
-- physical results are entered. Older casts have no recorded contact.
ALTER TABLE grimoria.magic_casts ADD COLUMN suppression_contacts jsonb
    CHECK (suppression_contacts IS NULL OR jsonb_typeof(suppression_contacts) = 'object');
