-- Only the response that opens a new guided draft receives this capability.
ALTER TABLE grimoria.builder_drafts ADD COLUMN discard_token uuid
    CHECK (discard_token IS NULL OR mode = 'guided');
