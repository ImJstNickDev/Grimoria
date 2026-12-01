    WHERE ($4::text IS NULL OR v.kind=$4)
      AND (NOT $8::boolean OR price.value IS NOT NULL)
      AND ($5='' OR to_tsvector('pg_catalog.simple',v.source_id || ' ' || v.source_name) @@ terms.query
             OR to_tsvector('pg_catalog.simple',v.kind) @@ terms.query
             OR EXISTS (
                 SELECT FROM grimoria.catalog_translations t
                 WHERE (t.release_id,t.entry_id)=(v.release_id,v.entry_id)
                   AND grimoria.catalog_search_words(t.name,t.aliases) @@ terms.query
             ))
    ORDER BY sort_supplement, sort_title, sort_source, sort_family, sort_edition, sort_local_name,
             lower(l.name), v.entry_id, v.pack_id, v.version, v.revision, v.release_id
    OFFSET $6::bigint LIMIT ($7::bigint + 1)
)
SELECT jsonb_build_object(
    'configured', EXISTS (SELECT FROM grimoria.campaign_catalog_locks WHERE campaign_id=$1),
    'nextOffset', CASE WHEN (SELECT count(*) FROM page)>$7 THEN $6+$7 END,
    'entries', ARRAY(
        SELECT jsonb_build_object(
            'reference', jsonb_build_object('packId',pack_id,'packVersion',version,
                                            'entryId',entry_id,'revision',revision),
            'kind',kind,'name',name,'source',source_id,'sourceName',source_name,'edition',edition,'family',family
        ) || CASE WHEN price IS NOT NULL THEN jsonb_build_object('price',price) ELSE '{}'::jsonb END
          || CASE WHEN thumbnail IS NOT NULL THEN jsonb_build_object(
              'thumbnailUrl', format('/api/v1/campaigns/%s/catalog/entries/%s/thumbnail?releaseId=%s&revision=%s',
                                    $1,entry_id,release_id,revision)
             ) ELSE '{}'::jsonb END
          || CASE WHEN background_data IS NOT NULL AND EXISTS(
               SELECT FROM grimoria.campaign_catalog_locks WHERE campaign_id=$1 AND ruleset='2024'
             ) THEN jsonb_build_object('_backgroundPolicy', jsonb_build_object(
               'data', background_data, 'homebrew', (
                 SELECT r.homebrew FROM grimoria.catalog_releases r WHERE r.id=page.release_id
               )
             )) ELSE '{}'::jsonb END
        FROM page ORDER BY sort_supplement, sort_title, sort_source, sort_family, sort_edition, sort_local_name,
                           lower(name), entry_id, pack_id, version, revision, release_id LIMIT $7
    )
)
