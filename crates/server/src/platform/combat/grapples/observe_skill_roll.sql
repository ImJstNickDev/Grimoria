SELECT t.status,t.revision,t.total
FROM grimoria.narrative_roll_targets t JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
JOIN grimoria.characters c ON (c.campaign_id,c.id,c.account_id)=(t.campaign_id,t.character_id,t.account_id)
JOIN grimoria.memberships m ON (m.campaign_id,m.account_id,m.joined_at)=(t.campaign_id,t.account_id,t.joined_at)
JOIN grimoria.accounts a ON a.id=t.account_id
WHERE (t.campaign_id,r.session_id,t.character_id,t.account_id,t.roll_id)=($1,$2,$3,$4,$5)
  AND r.kind='skill' AND r.stat=$6 AND m.role='player' AND m.revoked_at IS NULL
  AND NOT a.suspended AND c.status='active'
