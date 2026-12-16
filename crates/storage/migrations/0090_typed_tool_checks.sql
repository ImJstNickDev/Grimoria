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
                    AND help_context - ARRAY['kind','tool','toolReference'] = '{}'::jsonb
                    AND CASE
                        WHEN NOT (help_context ? 'toolReference') THEN true
                        WHEN jsonb_typeof(help_context->'toolReference') = 'object' THEN
                            kind IN ('ability', 'skill')
                            AND (help_context->'toolReference')
                                - ARRAY['entryId','packId','packVersion','revision'] = '{}'::jsonb
                            AND jsonb_typeof(help_context#>'{toolReference,entryId}') = 'string'
                            AND btrim(help_context#>>'{toolReference,entryId}') <> ''
                            AND jsonb_typeof(help_context#>'{toolReference,packId}') = 'string'
                            AND btrim(help_context#>>'{toolReference,packId}') <> ''
                            AND jsonb_typeof(help_context#>'{toolReference,packVersion}') = 'string'
                            AND btrim(help_context#>>'{toolReference,packVersion}') <> ''
                            AND CASE WHEN jsonb_typeof(help_context#>'{toolReference,revision}') = 'number'
                                THEN (help_context#>>'{toolReference,revision}') ~ '^[1-9][0-9]{0,9}$'
                                    AND (help_context#>>'{toolReference,revision}')::numeric <= 2147483647
                                ELSE false
                            END
                        ELSE false
                    END
                ELSE false
            END IS TRUE
        )
    );
