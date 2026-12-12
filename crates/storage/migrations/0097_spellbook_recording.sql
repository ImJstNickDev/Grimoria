CREATE TABLE grimoria.inventory_spellbook_entries (
    campaign_id uuid NOT NULL,
    item_id uuid NOT NULL,
    spell_release_id uuid NOT NULL,
    spell_entry_id text NOT NULL,
    spell_revision integer NOT NULL CHECK (spell_revision > 0),
    written_by_character_id uuid NOT NULL,
    source_item_id uuid NOT NULL CHECK (source_item_id <> item_id),
    PRIMARY KEY (campaign_id, item_id, spell_release_id, spell_entry_id),
    FOREIGN KEY (campaign_id, item_id)
        REFERENCES grimoria.inventory_items(campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (spell_release_id, spell_entry_id, spell_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision)
);
