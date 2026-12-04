CREATE INDEX catalog_ambiguous_official_homebrew
    ON grimoria.catalog_releases(campaign_id)
    WHERE homebrew AND pack_id LIKE 'official.%';
