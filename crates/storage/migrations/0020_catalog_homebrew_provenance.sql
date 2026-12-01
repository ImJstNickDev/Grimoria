ALTER TABLE grimoria.catalog_releases
    ADD COLUMN homebrew boolean NOT NULL DEFAULT false;

UPDATE grimoria.catalog_releases r
SET homebrew=true
WHERE EXISTS (
    SELECT FROM grimoria.homebrew_drafts d WHERE d.published_release_id=r.id
);
