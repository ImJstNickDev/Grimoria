WITH RECURSIVE candidates AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,e.revision,e.pack_id,e.version,r.pack_key
    FROM grimoria.catalog_entry_details e JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE e.kind='class' AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND ((e.release_id,e.entry_id)=($4,$5)
        OR EXISTS (SELECT FROM grimoria.campaign_catalog_entries active
            WHERE (active.campaign_id,active.release_id,active.entry_id)=($1,e.release_id,e.entry_id))
        OR EXISTS (SELECT FROM grimoria.catalog_references pin WHERE pin.campaign_id=$1
            AND (pin.character_id=$2 OR pin.character_id=$3)
            AND (pin.release_id,pin.entry_id,pin.revision)=(e.release_id,e.entry_id,e.revision)))
), equivalences AS (
    SELECT source.release_id,source.entry_id,target.release_id AS other_release,target.entry_id AS other_entry
    FROM candidates source JOIN grimoria.catalog_relations rel USING(release_id,entry_id)
    JOIN candidates target ON (target.release_id,target.entry_id)=(rel.target_release_id,rel.target_entry_id)
    WHERE rel.kind IN ('revisionOf','equivalentTo')
), edges AS (
    SELECT * FROM equivalences
    UNION
    SELECT other_release,other_entry,release_id,entry_id FROM equivalences
    UNION
    SELECT source.release_id,source.entry_id,target.release_id,target.entry_id
    FROM candidates source JOIN candidates target USING(pack_key,entry_id)
    WHERE source.release_id<>target.release_id
), reachable(release_id,entry_id) AS (
    SELECT $4::uuid,$5::text
    UNION
    SELECT edge.other_release,edge.other_entry FROM reachable
    JOIN edges edge USING(release_id,entry_id)
)
SELECT EXISTS (
    SELECT FROM reachable JOIN candidates c USING(release_id,entry_id)
      JOIN jsonb_to_recordset($6) AS held("packId" text,"packVersion" text,"entryId" text,revision integer)
        ON (c.pack_id,c.version,c.entry_id,c.revision)=(held."packId",held."packVersion",held."entryId",held.revision)
)
