-- A physical result can be applied once to each resolved recipient. The command
-- remains owned by HP or Combat. Only the Dungeon Master reads these links.
CREATE TABLE grimoria.magic_hit_point_results (
    cast_id uuid NOT NULL REFERENCES grimoria.magic_casts(id) ON DELETE CASCADE,
    result_index integer NOT NULL CHECK (result_index BETWEEN 0 AND 255),
    target_kind text NOT NULL CHECK (target_kind IN ('character','creature')),
    target_id uuid NOT NULL,
    command_id uuid NOT NULL,
    amount bigint NOT NULL CHECK (amount BETWEEN 0 AND 4294967295),
    effective_amount bigint NOT NULL CHECK (effective_amount BETWEEN 0 AND 4294967295),
    PRIMARY KEY (cast_id, result_index, target_kind, target_id)
);
