ALTER TABLE grimoria.narrative_rolls
    ADD COLUMN help_context jsonb,
    ADD CONSTRAINT narrative_roll_help_context_shape CHECK (
        help_context IS NULL OR (
            jsonb_typeof(help_context) = 'object'
            AND CASE help_context->>'kind'
                WHEN 'task' THEN kind IN ('ability', 'skill')
                    AND jsonb_typeof(help_context->'task') = 'string'
                    AND char_length(help_context->>'task') BETWEEN 1 AND 140
                    AND help_context - ARRAY['kind','task'] = '{}'::jsonb
                WHEN 'tool' THEN kind = 'custom'
                    AND jsonb_typeof(help_context->'tool') = 'string'
                    AND char_length(help_context->>'tool') BETWEEN 1 AND 125
                    AND help_context - ARRAY['kind','tool'] = '{}'::jsonb
                ELSE false
            END IS TRUE
        )
    );

ALTER TABLE grimoria.narrative_roll_targets
    ADD COLUMN base_roll_modes jsonb,
    ADD COLUMN help_used uuid,
    ADD CONSTRAINT narrative_roll_help_modes_shape CHECK (
        base_roll_modes IS NULL OR (
            jsonb_typeof(base_roll_modes) = 'object'
            AND jsonb_typeof(base_roll_modes->'advantage') = 'boolean'
            AND jsonb_typeof(base_roll_modes->'disadvantage') = 'boolean'
            AND base_roll_modes - ARRAY['advantage','disadvantage'] = '{}'::jsonb
        ) IS TRUE
    ),
    ADD CONSTRAINT narrative_roll_help_use_has_modes CHECK (
        help_used IS NULL OR base_roll_modes IS NOT NULL
    );
