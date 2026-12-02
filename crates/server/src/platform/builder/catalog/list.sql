WITH preferred AS (
    SELECT coalesce((
        SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2
    ), 'it') AS language
), terms AS (
    SELECT string_agg(quote_literal(token) || ':*', ' & ')::tsquery AS query
    FROM unnest(tsvector_to_array(to_tsvector('pg_catalog.simple',
        regexp_replace($5, '[[:punct:]]+', ' ', 'g')))) token
), visible AS MATERIALIZED (
    SELECT * FROM grimoria.catalog_visible_entries($1,$2,$3)
), price_currencies AS (
    SELECT release_id,entry_id,entry FROM visible WHERE kind='currency'
), page AS (
    SELECT v.release_id, v.pack_id, v.version, v.entry_id, v.revision, v.kind,
           v.source_id, v.source_name, v.edition, v.family, l.name, price.value AS price,
           CASE WHEN sort.by_book THEN v.family <> 'phb' END AS sort_supplement,
           CASE WHEN sort.by_book THEN lower(v.source_name) COLLATE "und-x-icu" END AS sort_title,
           CASE WHEN sort.by_book THEN v.source_id END AS sort_source,
           CASE WHEN sort.by_book THEN v.family END AS sort_family,
           CASE WHEN sort.by_book THEN v.edition END AS sort_edition,
           CASE WHEN sort.by_book THEN lower(l.name) COLLATE "und-x-icu" END AS sort_local_name,
           CASE WHEN v.kind IN ('species','lineage') AND (
               NOT (v.entry ? 'thumbnailSource') OR EXISTS (
                   SELECT FROM visible original
                   WHERE original.release_id=v.release_id
                     AND original.entry_id=v.entry->>'thumbnailSource'
               )
           ) THEN v.entry->>'thumbnail' END AS thumbnail,
           CASE WHEN v.kind='background' THEN v.entry->'data' END AS background_data
    FROM visible v
    CROSS JOIN preferred CROSS JOIN terms
    CROSS JOIN (SELECT $4::text IN ('species','lineage','class','subclass','background') AS by_book) sort
    CROSS JOIN LATERAL (
        SELECT t.name FROM grimoria.catalog_translations t
        WHERE (t.release_id,t.entry_id)=(v.release_id,v.entry_id)
          AND (split_part(t.language,'-',1)=preferred.language OR t.language='en')
        ORDER BY (t.language=preferred.language) DESC,
                 (split_part(t.language,'-',1)=preferred.language) DESC, t.language
        LIMIT 1
    ) l
