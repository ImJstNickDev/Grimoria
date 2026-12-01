WITH visible AS MATERIALIZED (
    SELECT release_id,entry_id,kind,source_id,source_name FROM grimoria.catalog_visible_entries($1,$2,$3)
), terms AS (
    SELECT string_agg(quote_literal(token) || ':*', ' & ')::tsquery AS query
    FROM unnest(tsvector_to_array(to_tsvector('pg_catalog.simple',
        regexp_replace($5,'[[:punct:]]+',' ','g')))) token
), hits AS (
    SELECT t.release_id,t.entry_id FROM grimoria.catalog_translations t, terms
    WHERE grimoria.catalog_search_words(t.name,t.aliases) @@ terms.query
    UNION ALL
    SELECT e.release_id,e.entry_id FROM grimoria.catalog_sources s
    JOIN grimoria.catalog_entries e USING(release_id,source_id) CROSS JOIN terms
    WHERE to_tsvector('pg_catalog.simple',s.source_id || ' ' || s.name) @@ terms.query
    UNION ALL
    SELECT e.release_id,e.entry_id FROM grimoria.catalog_entries e, terms
    WHERE to_tsvector('pg_catalog.simple',e.kind) @@ terms.query
), matches AS (
    SELECT v.release_id,v.entry_id FROM visible v
    WHERE ($6::text IS NULL OR v.kind=$6) AND ($7::text IS NULL OR v.source_id=$7)
      AND ($5='' OR (v.release_id,v.entry_id) IN (SELECT release_id,entry_id FROM hits))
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
