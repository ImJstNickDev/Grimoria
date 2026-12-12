ALTER TABLE grimoria.weapon_bonus_allocations
    ADD COLUMN released_revision integer CHECK (released_revision > 0),
    ADD CONSTRAINT weapon_allocation_holding_exclusive
        CHECK (held_revision IS NULL OR released_revision IS NULL);
