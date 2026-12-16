SELECT form.release_id, form.pack_id, form.version, form.entry_id,
       form.revision, label.summary->>'name' AS name,
       form.entry#>'{data,statBlock}' AS block
FROM grimoria.campaign_catalog_entries form
LEFT JOIN LATERAL grimoria.catalog_localized_entry(form.release_id,form.entry_id,'it') label ON true
WHERE form.campaign_id=$1 AND form.kind='creature'
  AND ($3::text IS NULL OR form.entry#>>'{data,statBlock,type}'=$3)
  AND ($2::double precision IS NULL OR (form.entry#>>'{data,statBlock,challenge}')::double precision <= $2)
  AND ($8::jsonb IS NOT NULL OR label.summary IS NOT NULL)
  AND ($4='' OR position(lower($4) IN lower(label.summary->>'name'))>0)
  AND NOT EXISTS (
      SELECT FROM jsonb_array_elements(form.entry#>'{data,statBlock,movement}') AS rate
      WHERE rate->>'mode'=ANY($5)
  )
  AND NOT ((form.entry#>>'{data,statBlock,type}')=ANY($6))
  AND ($7::text[] IS NULL OR (form.entry#>>'{data,statBlock,size}')=ANY($7))
  AND ($8::jsonb IS NULL OR (
      form.pack_id=$8->>'packId' AND form.version=$8->>'packVersion'
      AND form.entry_id=$8->>'entryId' AND form.revision=($8->>'revision')::int
  ))
ORDER BY label.summary->>'name',form.pack_id,form.entry_id
LIMIT 80
