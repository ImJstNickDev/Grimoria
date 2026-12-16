ALTER TABLE grimoria.combat_bound_creature_calls
    ADD COLUMN life_state jsonb CHECK (jsonb_typeof(life_state) = 'object');
