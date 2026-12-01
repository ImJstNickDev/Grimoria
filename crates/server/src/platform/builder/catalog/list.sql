WITH preferred AS (
    SELECT coalesce((
        SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2
    ), 'it') AS language
), terms AS (
    SELECT string_agg(quote_literal(token) || ':*', ' & ')::tsquery AS query
    FROM unnest(tsvector_to_array(to_tsvector('pg_catalog.simple',
        regexp_replace($5, '[[:punct:]]+', ' ', 'g')))) token
), rates(symbol, copper_rate) AS (
    VALUES ('cp',1), ('sp',10), ('ep',50), ('gp',100), ('pp',1000)
), visible AS MATERIALIZED (
    SELECT * FROM grimoria.catalog_visible_entries($1,$2,$3)
), page AS (
    SELECT v.release_id, v.pack_id, v.version, v.entry_id, v.revision, v.kind,
           v.source_id, v.source_name, v.edition, l.name, price.value AS price
    FROM visible v
    CROSS JOIN preferred CROSS JOIN terms
    CROSS JOIN LATERAL (
        SELECT t.name FROM grimoria.catalog_translations t
        WHERE (t.release_id,t.entry_id)=(v.release_id,v.entry_id)
          AND (split_part(t.language,'-',1)=preferred.language OR t.language='en')
        ORDER BY (t.language=preferred.language) DESC,
                 (split_part(t.language,'-',1)=preferred.language) DESC, t.language
        LIMIT 1
    ) l
    LEFT JOIN LATERAL (
        SELECT jsonb_strip_nulls(jsonb_build_object(
            'amount', amount.value, 'currency', rate.symbol, 'quantityStep', nullif(lot.step,1)
        )) AS value
        FROM grimoria.catalog_relations r
        JOIN visible c ON (c.release_id,c.entry_id)=(r.target_release_id,r.target_entry_id)
        JOIN rates rate ON rate.symbol=lower(c.entry#>>'{data,symbol}')
        CROSS JOIN LATERAL (VALUES (CASE WHEN jsonb_typeof(v.entry#>'{data,cost,amount}')='number'
            THEN (v.entry#>>'{data,cost,amount}')::numeric END)) amount(value)
        CROSS JOIN LATERAL (VALUES (amount.value * rate.copper_rate)) copper(value)
        CROSS JOIN LATERAL (VALUES (power(10::numeric, min_scale(copper.value)))) scale(value)
        CROSS JOIN LATERAL (VALUES (div(scale.value,gcd(scale.value,trunc(copper.value*scale.value))))) lot(step)
        WHERE (r.release_id,r.entry_id)=(v.release_id,v.entry_id)
          AND r.kind='/cost/currency/target' AND c.kind='currency'
          AND v.kind IN ('item','equipment','weapon','armor','shield','magic-item')
          AND copper.value >= 0 AND lot.step <= 1000 AND copper.value * lot.step <= 9007199254740991
          AND (NOT (c.entry->'data' ? 'exchange') OR EXISTS (
              SELECT FROM grimoria.catalog_relations exchange
              JOIN visible target ON (target.release_id,target.entry_id)=(exchange.target_release_id,exchange.target_entry_id)
              JOIN rates target_rate ON target_rate.symbol=lower(target.entry#>>'{data,symbol}')
              WHERE (exchange.release_id,exchange.entry_id)=(c.release_id,c.entry_id)
                AND exchange.kind='/exchange/currency/target' AND target.kind='currency'
                AND CASE WHEN jsonb_typeof(c.entry#>'{data,exchange,amount}')='number'
                    THEN (c.entry#>>'{data,exchange,amount}')::numeric * target_rate.copper_rate=rate.copper_rate END
          ))
    ) price ON true
    WHERE ($4::text IS NULL OR v.kind=$4)
      AND (NOT $8::boolean OR price.value IS NOT NULL)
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
        ) || CASE WHEN price IS NOT NULL THEN jsonb_build_object('price',price) ELSE '{}'::jsonb END
        FROM page ORDER BY lower(name),entry_id,release_id LIMIT $7
    )
)
