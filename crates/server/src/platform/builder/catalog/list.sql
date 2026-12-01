WITH preferred AS (
    SELECT coalesce((
        SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2
    ), 'it') AS language
), terms AS (
    SELECT string_agg(quote_literal(token) || ':*', ' & ')::tsquery AS query
    FROM unnest(tsvector_to_array(to_tsvector('pg_catalog.simple',
        regexp_replace($5, '[[:punct:]]+', ' ', 'g')))) token
), page AS (
    SELECT v.release_id, v.pack_id, v.version, v.entry_id, v.revision, v.kind,
           v.source_id, v.source_name, v.edition, l.name
    FROM grimoria.catalog_visible_entries($1,$2,$3) v
    CROSS JOIN preferred CROSS JOIN terms
    CROSS JOIN LATERAL (
        SELECT t.name FROM grimoria.catalog_translations t
        WHERE (t.release_id,t.entry_id)=(v.release_id,v.entry_id)
          AND (split_part(t.language,'-',1)=preferred.language OR t.language='en')
        ORDER BY (t.language=preferred.language) DESC,
                 (split_part(t.language,'-',1)=preferred.language) DESC, t.language
        LIMIT 1
    ) l
    WHERE ($4::text IS NULL OR v.kind=$4)
      AND ($5='' OR to_tsvector('pg_catalog.simple',v.source_id || ' ' || v.source_name) @@ terms.query
             OR to_tsvector('pg_catalog.simple',v.kind) @@ terms.query
             OR EXISTS (
                 SELECT FROM grimoria.catalog_translations t
                 WHERE (t.release_id,t.entry_id)=(v.release_id,v.entry_id)
                   AND grimoria.catalog_search_words(t.name,t.aliases) @@ terms.query
             ))
    ORDER BY lower(l.name), v.entry_id, v.release_id
    OFFSET $6::bigint LIMIT ($7::bigint + 1)
)
SELECT jsonb_build_object(
    'configured', EXISTS (SELECT FROM grimoria.campaign_catalog_locks WHERE campaign_id=$1),
    'nextOffset', CASE WHEN (SELECT count(*) FROM page)>$7 THEN $6+$7 END,
    'entries', ARRAY(
        SELECT jsonb_build_object(
            'reference', jsonb_build_object('packId',pack_id,'packVersion',version,
                                            'entryId',entry_id,'revision',revision),
            'kind',kind,'name',name,'source',source_id,'sourceName',source_name,'edition',edition
        )
        FROM page ORDER BY lower(name),entry_id,release_id LIMIT $7
    )
)
