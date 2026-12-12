ALTER TABLE grimoria.narrative_rolls
    DROP CONSTRAINT narrative_roll_help_context_shape,
    ADD CONSTRAINT narrative_roll_help_context_shape CHECK (
        help_context IS NULL OR (
            jsonb_typeof(help_context) = 'object'
            AND CASE help_context->>'kind'
                WHEN 'task' THEN kind IN ('ability', 'skill')
                    AND jsonb_typeof(help_context->'task') = 'string'
                    AND char_length(help_context->>'task') BETWEEN 1 AND 140
                    AND help_context - ARRAY['kind','task'] = '{}'::jsonb
                WHEN 'tool' THEN kind IN ('ability', 'skill', 'custom')
                    AND jsonb_typeof(help_context->'tool') = 'string'
                    AND char_length(help_context->>'tool') BETWEEN 1 AND 125
                    AND help_context - ARRAY['kind','tool'] = '{}'::jsonb
                ELSE false
            END IS TRUE
        )
    );
