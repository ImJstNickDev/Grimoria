WITH visible AS MATERIALIZED (
    SELECT release_id,entry_id,kind,source_id,source_name FROM grimoria.catalog_visible_entries($1,$2,$3)
), terms AS (
    SELECT string_agg(quote_literal(token) || ':*', ' & ')::tsquery AS query
    FROM unnest(tsvector_to_array(to_tsvector('pg_catalog.simple',$5))) token
), matches AS (
    SELECT v.release_id,v.entry_id FROM visible v
    WHERE ($6::text IS NULL OR v.kind=$6) AND ($7::text IS NULL OR v.source_id=$7)
      AND ($5='' OR strpos(lower(v.kind),lower($5))>0 OR strpos(lower(v.source_name),lower($5))>0
        OR strpos(lower(v.source_id),lower($5))>0 OR EXISTS (
            SELECT FROM grimoria.catalog_translations t, terms
            WHERE t.release_id=v.release_id AND t.entry_id=v.entry_id
              AND grimoria.catalog_search_words(t.name,t.aliases) @@ terms.query
        ))
), page AS (
    SELECT l.summary FROM matches m
    CROSS JOIN LATERAL grimoria.catalog_localized_entry(m.release_id,m.entry_id,$4) l
    ORDER BY lower(l.summary->>'name'), m.entry_id LIMIT $8 OFFSET $9
)
SELECT jsonb_build_object(
    'items',ARRAY(SELECT summary FROM page ORDER BY lower(summary->>'name'),summary->>'id'),
    'total',(SELECT count(*) FROM matches),
    'facets',jsonb_build_object(
        'sources', ARRAY(SELECT jsonb_build_object('id',source_id,'name',min(source_name))
            FROM visible GROUP BY source_id ORDER BY lower(min(source_name)),source_id),
        'kinds',ARRAY(SELECT DISTINCT kind FROM visible ORDER BY kind)
    )
)
