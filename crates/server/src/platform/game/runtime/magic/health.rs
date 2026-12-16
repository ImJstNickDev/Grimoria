//! Receipt linking a physical result to the Dungeon Master's normal HP command.
use super::{consequences::Cast, *};
use grimoria_compendium::hit_points::{DamageBasis, DamagePart};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct CastResultLink {
    cast_id: Uuid,
    result_index: u8,
    reported_total: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    cast_revision: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save_outcome: Option<saving_throw::Outcome>,
}

pub(in crate::platform) enum HealthRecipient {
    Character {
        id: Uuid,
        previous_revision: i32,
    },
    Creature {
        participant: Uuid,
        presentation: Uuid,
    },
}

impl HealthRecipient {
    fn kind(&self) -> &'static str {
        match self {
            Self::Character { .. } => "character",
            Self::Creature { .. } => "creature",
        }
    }

    fn id(&self) -> Uuid {
        match self {
            Self::Character { id, .. }
            | Self::Creature {
                participant: id, ..
            } => *id,
        }
    }
}

#[derive(sqlx::FromRow)]
struct Settlement {
    result_index: i32,
    target_kind: String,
    target_id: Uuid,
    amount: i64,
    effective_amount: i64,
    command_id: Uuid,
    save_outcome: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Protection {
    target_kind: String,
    target_id: Uuid,
    status: String,
}

async fn protections(
    tx: &mut Tx<'_>,
    id: Uuid,
    cast: &Cast,
    before: Option<(Uuid, i32)>,
) -> Result<Vec<Protection>> {
    if !cast.projectiles {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as("SELECT target_kind,target_id,'prevented'::text AS status
        FROM grimoria.magic_projectile_protections WHERE cast_id=$1
        UNION ALL
        SELECT 'character',r.character_id,'pending' FROM grimoria.spell_reactions r
        JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(r.campaign_id,r.character_id)
        WHERE r.origin_cast_id=$1 AND r.trigger='magicMissile' AND r.status='pending'
        AND r.expires_at>now() AND r.sheet_revision=CASE WHEN s.character_id=$2 THEN $3 ELSE s.revision END AND grimoria.magic_reaction_origin_open(r)")
        .bind(id).bind(before.map(|b| b.0)).bind(before.map(|b| b.1)).fetch_all(&mut **tx).await?)
}

fn targets_for_result<'a>(cast: &'a Cast, result: &Value) -> Result<&'a [Target]> {
    let targets = &cast.selection.targets;
    if let Some(index) = result["targetIndex"].as_u64() {
        let target = usize::try_from(index)
            .ok()
            .and_then(|i| targets.get(i))
            .ok_or_else(stale)?;
        return Ok(std::slice::from_ref(target));
    }
    Ok(targets)
}

fn recipient_limit(targets: &[Target]) -> Option<usize> {
    (!targets.is_empty()
        && !targets
            .iter()
            .any(|target| matches!(target, Target::Area { .. })))
    .then_some(targets.len())
}

fn eligible(targets: &[Target], named: &Target, self_target: bool) -> bool {
    targets.is_empty()
        || targets.iter().any(|target| match target {
            Target::Area { .. } | Target::Description { .. } => true,
            Target::Caster => self_target,
            target => target == named,
        })
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/magic/{cast}/health",
        get(view),
    )
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let session = live_session(&mut tx, campaign)
        .await?
        .ok_or_else(Problem::missing)?;
    let cast = consequences::read(&mut tx, campaign, id, session).await?;
    let mut results = Vec::new();
    if let Some(entries) = cast
        .result
        .as_ref()
        .and_then(|result| result["entries"].as_array())
        && matches!(cast.status.as_str(), "confirmed" | "resolved")
    {
        let sheets = cast.recipients(&mut tx, campaign, id).await?;
        let creatures = cast.creatures(&mut tx, &actor, campaign, id).await?;
        let settled: Vec<Settlement> = sqlx::query_as("SELECT result_index,target_kind,target_id,amount,effective_amount,command_id,save_outcome FROM grimoria.magic_hit_point_results WHERE cast_id=$1")
            .bind(id).fetch_all(&mut *tx).await?;
        let wards = protections(&mut tx, id, &cast, None).await?;
        let budget = recipients::Budget::read(&mut tx, id, &cast).await?;
        for (index, entry) in entries.iter().enumerate() {
            if !matches!(entry["kind"].as_str(), Some("healing" | "damage")) {
                continue;
            }
            let declared = targets_for_result(&cast, entry)?;
            let receipt = |kind: &str, id: Uuid| {
                settled
                    .iter()
                    .find(|row| {
                        row.result_index == index as i32
                            && row.target_kind == kind
                            && row.target_id == id
                    })
                    .map(|r| {
                        let mut decision = json!({"amount":r.amount,"effectiveAmount":r.effective_amount,"commandId":r.command_id});
                        if let Some(outcome) = &r.save_outcome {
                            decision["saveOutcome"] = json!(outcome);
                        }
                        decision
                    })
            };
            let protection = |kind: &str, id: Uuid| {
                wards
                    .iter()
                    .find(|p| {
                        entry["kind"] == "damage" && p.target_kind == kind && p.target_id == id
                    })
                    .map(|p| &p.status)
            };
            let mut targets = Vec::new();
            for s in &sheets {
                if eligible(
                    declared,
                    &Target::Person { id: s.token },
                    s.character_id == cast.character_id,
                ) && recipients::Budget::permits(budget.as_ref(), "character", s.character_id)
                {
                    targets.push(json!({"kind":"character","id":s.character_id,"revision":s.revision,"name":s.name,"settled":receipt("character",s.character_id),"damageProtection":protection("character",s.character_id),"antimagicProtected":s.antimagic_protected,"manualDamage":s.manual_damage}));
                }
            }
            for c in &creatures {
                let id = uuid(&c["participantId"])?;
                let token = uuid(&c["presentationId"])?;
                if (eligible(declared, &Target::Creature { id: token }, false)
                    || eligible(declared, &Target::Creature { id }, false))
                    && recipients::Budget::permits(budget.as_ref(), "creature", id)
                {
                    targets.push(json!({"kind":"creature","id":id,"encounterId":c["encounterId"],"revision":c["expectedRevision"],"name":c["name"],"settled":receipt("creature",id),"damageProtection":protection("creature",id),"antimagicProtected":cast.blocks_creature(id),"manualDamage":c["manualDamage"]}));
                }
            }
            if let Some(limit) = recipient_limit(declared)
                && settled
                    .iter()
                    .filter(|row| row.result_index == index as i32)
                    .count()
                    >= limit
            {
                targets.retain(|candidate| !candidate["settled"].is_null());
            }
            let mut result = json!({"resultIndex":index,"kind":entry["kind"],"reportedTotal":entry["total"],"targets":targets});
            if let Some(parts) = entry.get("damageComponents") {
                result["damageComponents"] = parts.clone();
            }
            if let Some(save) = saving_throw::Damage::for_result(&cast, entry)? {
                result["saveDamage"] = json!(save);
            }
            results.push(result);
        }
    }
    tx.commit().await?;
    Ok(Json(
        json!({"sessionId":session,"membershipEpoch":actor.membership_epoch,"castRevision":cast.revision,"results":results}),
    ))
}

fn uuid(v: &Value) -> Result<Uuid> {
    serde_json::from_value(v.clone()).map_err(|_| Problem::internal())
}

pub(super) async fn require_unapplied(tx: &mut Tx<'_>, cast: Uuid, index: usize) -> Result<()> {
    let index = i32::try_from(index).map_err(|_| stale())?;
    if sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.magic_hit_point_results WHERE cast_id=$1 AND result_index=$2)")
        .bind(cast).bind(index).fetch_one(&mut **tx).await? {
        return Err(Problem::conflict("Il Dungeon Master ha già applicato questo risultato."));
    }
    Ok(())
}

pub(in crate::platform) struct HealthDecision {
    pub kind: &'static str,
    pub amount: u32,
    pub effective: u32,
    pub damage: Option<(DamageBasis, Vec<DamagePart>)>,
}

impl CastResultLink {
    pub(in crate::platform) async fn register(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        session: Option<Uuid>,
        actor: &GameActor,
        recipient: HealthRecipient,
        decision: HealthDecision,
        command: Uuid,
    ) -> Result<()> {
        if !actor.is_dm {
            return Err(Problem::forbidden());
        }
        let session = session.ok_or_else(stale)?;
        // Serialise a co-DM allocation and detect a replacement of the physical roll.
        sqlx::query("SELECT id FROM grimoria.magic_casts WHERE campaign_id=$1 AND id=$2 AND session_id=$3 FOR UPDATE")
            .bind(campaign).bind(self.cast_id).bind(session).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
        let cast = consequences::read(tx, campaign, self.cast_id, session).await?;
        let entry = cast
            .result
            .as_ref()
            .and_then(|r| r["entries"].get(usize::from(self.result_index)))
            .ok_or_else(stale)?;
        if !cast.legal_target()
            || !matches!(cast.status.as_str(), "confirmed" | "resolved")
            || entry["kind"] != decision.kind
            || entry["total"] != self.reported_total
        {
            return Err(stale());
        }
        let original = matches!(decision.damage.as_ref(), Some((DamageBasis::Original, _)));
        if self.save_outcome.is_some() || (original && saving_throw::independent_damage(&cast)) {
            if self.cast_revision != Some(cast.revision) {
                return Err(stale());
            }
            let (basis, parts) = decision
                .damage
                .as_ref()
                .ok_or_else(|| Problem::bad("L’esito del tiro salvezza richiede un danno."))?;
            let rule = saving_throw::Damage::for_result(&cast, entry)?.ok_or_else(|| {
                Problem::bad("Il tiro salvezza richiede la risoluzione al tavolo.")
            })?;
            rule.require_amount(self.save_outcome, *basis, parts)?;
        } else if let Some((basis, parts)) = &decision.damage {
            if let Some(components) = entry.get("damageComponents") {
                if self.cast_revision != Some(cast.revision) {
                    return Err(stale());
                }
                damage::require_amounts(components, *basis, parts)?;
            } else if *basis != DamageBasis::Final {
                return Err(Problem::bad("Conferma un danno finale deciso al tavolo."));
            }
        }
        let targets = targets_for_result(&cast, entry)?;
        let allowed = match recipient {
            HealthRecipient::Character { id, .. } => {
                let rows = cast.recipients(tx, campaign, self.cast_id).await?;
                rows.iter().any(|s| {
                    s.character_id == id
                        && eligible(
                            targets,
                            &Target::Person { id: s.token },
                            id == cast.character_id,
                        )
                })
            }
            HealthRecipient::Creature {
                participant,
                presentation,
            } => {
                eligible(targets, &Target::Creature { id: participant }, false)
                    || eligible(targets, &Target::Creature { id: presentation }, false)
            }
        };
        if !allowed {
            return Err(Problem::conflict(
                "Il destinatario non corrisponde al risultato comunicato.",
            ));
        }
        let antimagic_protected = match recipient {
            HealthRecipient::Character { id, .. } => cast.blocks_character(id),
            HealthRecipient::Creature { participant, .. } => cast.blocks_creature(participant),
        };
        if antimagic_protected {
            return Err(Problem::conflict(
                "Il destinatario era protetto dall’antimagia al rilascio del lancio.",
            ));
        }
        // The HP domain already wrote the tentative sheet in this transaction.
        // Match a pending reaction against the revision that accepted the HP command.
        let before = match recipient {
            HealthRecipient::Character {
                id,
                previous_revision,
            } => Some((id, previous_revision)),
            HealthRecipient::Creature { .. } => None,
        };
        if decision.kind == "damage"
            && let Some(protection) = protections(tx, self.cast_id, &cast, before)
                .await?
                .into_iter()
                .find(|p| p.target_kind == recipient.kind() && p.target_id == recipient.id())
        {
            return Err(Problem::conflict(if protection.status == "prevented" {
                "Il destinatario era protetto dai proiettili di questo lancio."
            } else {
                "Risolvi prima la reazione ai proiettili per questo destinatario."
            }));
        }
        let budget = recipients::Budget::read(tx, self.cast_id, &cast).await?;
        recipients::Budget::require(budget.as_ref(), recipient.kind(), recipient.id())?;
        let index = i32::from(self.result_index);
        if let Some(limit) = recipient_limit(targets) {
            let used:i64=sqlx::query_scalar("SELECT count(*) FROM grimoria.magic_hit_point_results WHERE cast_id=$1 AND result_index=$2")
                .bind(self.cast_id).bind(index).fetch_one(&mut **tx).await?;
            if used >= limit as i64 {
                return Err(Problem::conflict(
                    "Il risultato è già stato applicato ai suoi destinatari.",
                ));
            }
        }
        let inserted=sqlx::query("INSERT INTO grimoria.magic_hit_point_results(cast_id,result_index,target_kind,target_id,command_id,amount,effective_amount,save_outcome) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING")
            .bind(self.cast_id).bind(index).bind(recipient.kind()).bind(recipient.id()).bind(command).bind(i64::from(decision.amount)).bind(i64::from(decision.effective)).bind(self.save_outcome.map(saving_throw::Outcome::key)).execute(&mut **tx).await?;
        if inserted.rows_affected() != 1 {
            return Err(Problem::conflict(
                "Il risultato è già stato applicato a questo destinatario.",
            ));
        }
        crate::platform::events::changed_for_dms(tx, campaign, "magic.changed").await
    }
}
