//! Materialization and lifecycle for creatures authorized by pinned Magic sources.
use super::{model::*, *};
use game::{
    effects::{self, suppression::Origin},
    equipment::{
        self,
        weapon_allocation::{Holding, active_item_holding},
    },
    inventory::{self, Item},
};
use grimoria_compendium::{
    builder::EntryRef,
    hit_points::DamageType,
    summons::{Action, Definition, Initiative, SummonVariant},
};

pub(in crate::platform) mod object_form;

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Source {
    Item {
        character_id: Uuid,
        item_id: Uuid,
        item_revision: i32,
        expected_provider: Option<Reference>,
    },
    Cast {
        cast_id: Uuid,
        cast_revision: i32,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Placement {
    position: String,
    distance_feet: u32,
    unoccupied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    visible_to_caster: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Creation {
    source: Source,
    placement: Placement,
    shared_resistance: Option<DamageType>,
    initiative_total: Option<i32>,
    recorded_action: Option<Uuid>,
    held_at_table: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ItemChange {
    character_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    occurrence: Option<u32>,
    property_present: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct End {
    participant_id: Uuid,
    summon_id: Uuid,
    recorded_action: Option<Uuid>,
    elapsed_minutes: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Restore {
    summon_id: Uuid,
    elapsed_minutes: Option<u32>,
    initiative_total: Option<i32>,
    position: String,
    unoccupied: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhaseCreation {
    participant_id: Uuid,
    placements: Vec<Placement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParkedEnd {
    summon_id: Uuid,
    outcome: String,
    elapsed_minutes: Option<u32>,
}

#[derive(sqlx::FromRow)]
struct Cast {
    id: Uuid,
    character_id: Uuid,
    account_id: Uuid,
    membership_epoch: Uuid,
    joined_at: time::OffsetDateTime,
    revision: i32,
    release_id: Uuid,
    reference: DbJson<EntryRef>,
    name: String,
    profile: DbJson<Definition>,
    origin: Option<DbJson<Origin>>,
    concentration_id: Option<Uuid>,
    requires_focus: bool,
    level: Option<i32>,
    variant_id: Option<String>,
}

struct Authorized {
    caster: Uuid,
    release: Uuid,
    reference: EntryRef,
    concentration: Option<Uuid>,
    origin: Option<Origin>,
    item: Option<Item>,
    item_provider: Option<(Reference, String)>,
    cast: Option<Uuid>,
    cast_level: Option<u8>,
    variant_id: Option<String>,
    profile: Definition,
}

fn unavailable() -> Problem {
    Problem::conflict("Questa evocazione non è disponibile.")
}

async fn casts(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    id: Option<Uuid>,
) -> Result<Vec<Cast>> {
    Ok(sqlx::query_as(
        "SELECT v.id, v.character_id, c.account_id, v.membership_epoch, m.joined_at, v.revision,
                e.release_id, v.selection->'spell' AS reference, tr.summary->>'name' AS name,
                e.entry#>'{data,summon}' AS profile, (v.preview->>'concentrationAfter')::uuid AS concentration_id,
                v.suppression_contacts->'origin' AS origin,
                COALESCE(v.preview#>'{option,concentration}'='true'::jsonb,false) AS requires_focus,
                (v.selection->>'level')::integer AS level, v.selection->>'summonVariant' AS variant_id
         FROM grimoria.magic_casts v
         JOIN grimoria.catalog_entries e ON e.release_id=v.spell_release_id AND e.entry_id=v.selection#>>'{spell,entryId}'
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
             COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$5),'it')) tr
         JOIN grimoria.characters c ON c.campaign_id=v.campaign_id AND c.id=v.character_id
         JOIN grimoria.memberships m ON m.campaign_id=c.campaign_id AND m.account_id=c.account_id
         JOIN grimoria.accounts a ON a.id=m.account_id
         WHERE v.campaign_id=$1 AND v.session_id=$2 AND (v.encounter_id IS NULL OR v.encounter_id=$3)
           AND ($4::uuid IS NULL OR v.id=$4) AND v.status IN ('confirmed','resolved')
           AND v.summon_superseded_by IS NULL
           AND v.selection->>'reactionId' IS NULL
           AND NOT v.preview ? 'sentientCasting'
           AND (v.target_use_outcome IS NULL OR v.target_use_outcome='eligible')
           AND e.entry#>'{data,summon}' IS NOT NULL AND c.status='active'
           AND m.revoked_at IS NULL AND NOT a.suspended
           AND NOT EXISTS (SELECT FROM grimoria.combat_summons x WHERE x.cast_id=v.id)
           AND (v.preview->>'concentrationAfter' IS NULL OR EXISTS (
               SELECT FROM grimoria.character_concentrations cc
               WHERE cc.campaign_id=v.campaign_id AND cc.character_id=v.character_id
                 AND cc.id=(v.preview->>'concentrationAfter')::uuid AND cc.ended_at IS NULL
           ))
         ORDER BY v.created_at DESC LIMIT 100",
    ).bind(scope.campaign).bind(s.session).bind(s.enc.id).bind(id).bind(scope.actor.account_id).fetch_all(&mut **tx).await?
        .into_iter().filter(|v: &Cast| v.profile.0.provider(v.variant_id.as_deref()).is_some()
            && v.membership_epoch == game::membership_epoch(scope.campaign, v.account_id, v.joined_at)
            && s.enc.participants.iter().any(|p| uid(p, "characterId") == Some(v.character_id)
                && uid(p, "epoch") == Some(v.membership_epoch))).collect())
}

fn item_profile(item: &Item) -> Result<Option<Definition>> {
    item.definition
        .pointer("/mechanics/data/summon")
        .map(|value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()))
        .transpose()
}

fn item_ready(item: &Item, profile: &Definition) -> bool {
    let Some(activation) = &profile.item_activation else {
        return false;
    };
    (!equipment::attunement_required(&item.definition) || item.runtime["attuned"] == true)
        && (!activation.requires_equipped || item.runtime["equipped"] == true)
        && (!activation.recover_at_dawn || item.runtime["summonDawnPending"] != true)
        && activation
            .instance_property
            .as_ref()
            .is_none_or(|key| item.runtime["summonProperty"] == *key)
}

fn require_item_holding(holding: Holding, held_at_table: Option<bool>) -> Result<bool> {
    match (holding, held_at_table) {
        (Holding::Held, None) => Ok(false),
        (Holding::Unobserved, Some(true)) => Ok(true),
        (Holding::Released, _) => Err(Problem::conflict("L’oggetto risulta rilasciato.")),
        (Holding::Unobserved, _) => Err(Problem::conflict(
            "Attesta che il portatore impugna l’oggetto.",
        )),
        (Holding::Held, Some(_)) => Err(Problem::bad(
            "L’impugnatura di questo esemplare è già registrata.",
        )),
    }
}

struct ItemBinding {
    release: Uuid,
    reference: EntryRef,
    provider: (Reference, String),
}

async fn item_binding(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    item: &Item,
    profile: &Definition,
) -> Result<Option<ItemBinding>> {
    let Some(provider) = profile.provider(None) else {
        return Ok(None);
    };
    let Some(reference) = item
        .definition
        .get("reference")
        .filter(|value| !value.is_null())
    else {
        return Ok(None);
    };
    let reference: EntryRef = decode(reference.clone())?;
    let release = sqlx::query_scalar(
        "SELECT e.release_id FROM grimoria.catalog_visible_entries($1,$2,true) e
         WHERE e.pack_id=$3 AND e.version=$4 AND e.entry_id=$5 AND e.revision=$6 AND e.kind='magic-item'
           AND e.entry#>'{data,summon}'=$7 AND ($8::uuid IS NULL OR e.release_id=$8)",
    ).bind(scope.campaign).bind(scope.actor.account_id).bind(&reference.pack_id)
        .bind(&reference.pack_version).bind(&reference.entry_id).bind(reference.revision)
        .bind(&item.definition["mechanics"]["data"]["summon"])
        .bind(uid(&item.definition["mechanics"], "releaseId"))
        .fetch_optional(&mut **tx).await?;
    let Some(release) = release else {
        return Ok(None);
    };
    // Fixed item summons can refer to an optional release in the campaign's
    // lock. Keep the exact printing from the acquired item's declaration.
    Ok(selected_target(tx, scope, provider)
        .await?
        .map(|provider| ItemBinding {
            release,
            reference,
            provider,
        }))
}

async fn authorize(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    source: Source,
) -> Result<Authorized> {
    match source {
        Source::Cast {
            cast_id,
            cast_revision,
        } => {
            let cast = casts(tx, scope, s, Some(cast_id))
                .await?
                .pop()
                .ok_or_else(unavailable)?;
            check_revision(cast.revision, cast_revision)?;
            if cast.requires_focus && cast.concentration_id.is_none() {
                return Err(unavailable());
            }
            Ok(Authorized {
                caster: cast.character_id,
                release: cast.release_id,
                reference: cast.reference.0,
                concentration: cast.concentration_id,
                origin: cast.origin.map(|value| value.0),
                item: None,
                item_provider: None,
                cast: Some(cast_id),
                cast_level: cast
                    .level
                    .and_then(|value| u8::try_from(value).ok())
                    .filter(|value| *value <= 9),
                variant_id: cast.variant_id,
                profile: cast.profile.0,
            })
        }
        Source::Item {
            character_id,
            item_id,
            item_revision,
            expected_provider,
        } => {
            options::require_module_tx(tx, scope.campaign, "character-builder").await?;
            let item =
                inventory::owned(tx, scope.campaign, character_id, item_id, item_revision).await?;
            let profile = item_profile(&item)?
                .filter(|profile| item_ready(&item, profile))
                .ok_or_else(unavailable)?;
            if !equipment::meets_stored_requirement(tx, scope.campaign, scope.actor, &item).await? {
                return Err(unavailable());
            }
            let binding = item_binding(tx, scope, &item, &profile)
                .await?
                .filter(|binding| {
                    expected_provider
                        .as_ref()
                        .is_none_or(|pin| pin == &binding.provider.0)
                })
                .ok_or_else(unavailable)?;
            Ok(Authorized {
                caster: character_id,
                release: binding.release,
                reference: binding.reference,
                concentration: None,
                origin: None,
                item: Some(item),
                item_provider: Some(binding.provider),
                cast: None,
                cast_level: None,
                variant_id: None,
                profile,
            })
        }
    }
}

async fn participant_index(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    cid: Uuid,
) -> Result<usize> {
    enrolled_participant_index(tx, scope, s, cid)
        .await?
        .ok_or_else(unavailable)
}

async fn enrolled_participant_index(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    cid: Uuid,
) -> Result<Option<usize>> {
    let enrolled = projection::viewers(tx, scope.campaign)
        .await?
        .into_iter()
        .any(|v| v.character == cid && projection::enrolled(s, &v));
    if !enrolled {
        return Ok(None);
    }
    Ok(s.enc
        .participants
        .iter()
        .position(|p| uid(p, "characterId") == Some(cid)))
}

async fn consume_action(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    index: usize,
    action: Action,
    recorded: Option<Uuid>,
) -> Result<()> {
    let pool = action.pool().filter(|_| s.enc.phase == Phase::Running);
    let Some(pool) = pool else {
        if recorded.is_some() {
            return Err(Problem::bad(
                "Questo utilizzo non richiede un’azione registrata.",
            ));
        }
        return Ok(());
    };
    let ctx = s.context(scope);
    rules::payment(
        tx,
        &ctx,
        &mut s.enc.participants[index],
        pool,
        recorded,
        true,
        rules::PaymentPurpose::Ability,
    )
    .await?;
    Ok(())
}

async fn selected_target(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    r: &EntryRef,
) -> Result<Option<(Reference, String)>> {
    crate::platform::catalog::provenance::ensure_snapshot(tx, scope.campaign, &json!(r)).await?;
    let resolved = sqlx::query_as(
        "SELECT e.release_id,tr.summary->>'name' FROM grimoria.catalog_visible_entries($1,$2,true) e
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) tr
         WHERE e.pack_id=$3 AND e.version=$4 AND e.entry_id=$5 AND e.revision=$6
           AND e.kind IN ('creature','npc') AND e.entry#>'{data,statBlock}' IS NOT NULL",
    ).bind(scope.campaign).bind(scope.actor.account_id).bind(&r.pack_id).bind(&r.pack_version)
        .bind(&r.entry_id).bind(r.revision).fetch_optional(&mut **tx).await?;
    Ok(resolved.map(|(release_id, name)| {
        (
            Reference {
                release_id,
                entry_id: r.entry_id.clone(),
                revision: r.revision,
            },
            name,
        )
    }))
}

async fn target(tx: &mut Tx<'_>, scope: &Scope<'_>, r: &EntryRef) -> Result<(Reference, String)> {
    selected_target(tx, scope, r).await?.ok_or_else(unavailable)
}

#[derive(sqlx::FromRow)]
struct VariantProvider {
    variant_id: String,
    release_id: Uuid,
    entry_id: String,
    revision: i32,
    stat_block: Value,
}

async fn variant_providers(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    source_release: Uuid,
    variants: &[SummonVariant],
) -> Result<Vec<VariantProvider>> {
    let choices = json!(variants);
    crate::platform::catalog::provenance::ensure_snapshot(tx, campaign, &choices).await?;
    Ok(sqlx::query_as(
        r#"WITH RECURSIVE closure(id) AS (
             SELECT $2::uuid UNION SELECT d.dependency_release_id FROM closure c
             JOIN grimoria.catalog_dependencies d ON d.release_id=c.id
         )
         SELECT choice.id AS variant_id, e.release_id, e.entry_id, e.revision,
                e.entry#>'{data,statBlock}' AS stat_block
         FROM jsonb_to_recordset($3) AS choice(id text, "statBlock" jsonb)
         JOIN grimoria.catalog_releases r ON r.pack_id=choice."statBlock"->>'packId'
           AND r.version=choice."statBlock"->>'packVersion' AND (r.campaign_id IS NULL OR r.campaign_id=$1)
         JOIN closure c ON c.id=r.id
         JOIN grimoria.catalog_entries e ON e.release_id=r.id AND e.entry_id=choice."statBlock"->>'entryId'
           AND e.revision=(choice."statBlock"->>'revision')::int
         WHERE e.kind IN ('creature','npc') AND e.entry#>'{data,statBlock}' IS NOT NULL
           AND NOT e.operational"#,
    ).bind(campaign).bind(source_release).bind(choices).fetch_all(&mut **tx).await?)
}

pub(in crate::platform) async fn available_variant_ids(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    source_release: Uuid,
    profile: &Definition,
) -> Result<std::collections::BTreeSet<String>> {
    Ok(
        variant_providers(tx, campaign, source_release, &profile.variants)
            .await?
            .into_iter()
            .filter(|provider| {
                !profile.shares_resistance
                    || !rules::unconditional_resistances(&provider.stat_block).is_empty()
            })
            .map(|provider| provider.variant_id)
            .collect(),
    )
}

pub(super) async fn create(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    payload: &Value,
) -> Result<Value> {
    let request: Creation = decode(payload.clone())?;
    let source = authorize(tx, scope, s, request.source).await?;
    let profile = &source.profile;
    let mut placement = request.placement;
    placement.position = placement.position.trim().into();
    if !placement.unoccupied
        || !(1..=240).contains(&placement.position.chars().count())
        || placement.distance_feet > profile.range_feet
    {
        return Err(Problem::bad(
            "Il Dungeon Master deve attestare uno spazio libero entro la distanza prevista.",
        ));
    }
    if profile.requires_visible_space && placement.visible_to_caster != Some(true) {
        return Err(Problem::bad(
            "Attesta che il lanciatore vede lo spazio scelto.",
        ));
    }
    let index = participant_index(tx, scope, s, source.caster).await?;
    let holding_attested = if let Some(item) = &source.item
        && profile
            .item_activation
            .as_ref()
            .is_some_and(|activation| activation.requires_held)
    {
        let holding = active_item_holding(tx, scope.campaign, s.enc.id, item).await?;
        require_item_holding(holding, request.held_at_table)?
    } else {
        if request.held_at_table.is_some() {
            return Err(Problem::bad(
                "Questa evocazione non richiede un’attestazione d’impugnatura.",
            ));
        }
        false
    };
    if profile.tracks_caster_duration() {
        let caster = required(&s.enc.participants[index], "id")?;
        game::concentration::bind_summon_duration(
            tx,
            scope.campaign,
            source.caster,
            source.concentration.ok_or_else(unavailable)?,
            s.enc.id,
            caster,
            s.enc.phase == Phase::Running && s.is_acting(caster),
            0,
        )
        .await?;
    }
    if profile.max_active.is_some() || source.cast.is_some() {
        let property = profile
            .item_activation
            .as_ref()
            .filter(|a| a.limit_per_creator)
            .and_then(|a| a.instance_property.as_deref());
        let (active, replacement_conflict): (i64, bool) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE CASE
                WHEN $7::text IS NOT NULL THEN s.creator_id=$3 AND s.profile#>>'{itemActivation,instanceProperty}'=$7
                WHEN $2::uuid IS NOT NULL THEN s.item_id=$2
                ELSE s.item_id IS NULL AND s.creator_id=$3 AND s.source_release_id=$4
                 AND s.source_entry_id=$5 AND s.source_revision=$6 END),
              COALESCE(bool_or($8 OR s.profile->>'recast'='replaceActive') FILTER (WHERE
                $2::uuid IS NULL AND s.cast_id IS NOT NULL AND s.transformed_item_id IS NULL
                AND s.creator_id=$3 AND s.source_entry_id=$5 AND p.pack_key=current_pack.pack_key),false)
              FROM grimoria.combat_summons s
              JOIN grimoria.catalog_releases p ON p.id=s.source_release_id
              JOIN grimoria.catalog_releases current_pack ON current_pack.id=$4
              WHERE s.campaign_id=$1 AND s.ended_at IS NULL",
        ).bind(scope.campaign).bind(source.item.as_ref().map(|item| item.id)).bind(source.caster)
            .bind(source.release).bind(&source.reference.entry_id).bind(source.reference.revision).bind(property)
            .bind(profile.recast.is_some()).fetch_one(&mut **tx).await?;
        if replacement_conflict
            || profile
                .max_active
                .is_some_and(|maximum| active >= i64::from(maximum))
        {
            return Err(unavailable());
        }
    }
    let (reference, name, pinned_block) = if let Some((reference, name)) = source.item_provider {
        (reference, name, None)
    } else if let Some(id) = &source.variant_id {
        let variant = profile
            .variants
            .iter()
            .find(|row| row.id == *id)
            .ok_or_else(unavailable)?;
        let provider = variant_providers(
            tx,
            scope.campaign,
            source.release,
            std::slice::from_ref(variant),
        )
        .await?
        .pop()
        .ok_or_else(unavailable)?;
        let reference = Reference {
            release_id: provider.release_id,
            entry_id: provider.entry_id,
            revision: provider.revision,
        };
        let name = sqlx::query_scalar(
            "SELECT tr.summary->>'name' FROM grimoria.catalog_localized_entry($1,$2,
                COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$3),'it')) tr",
        ).bind(reference.release_id).bind(&reference.entry_id).bind(scope.actor.account_id)
         .fetch_one(&mut **tx).await?;
        (reference, name, Some(provider.stat_block))
    } else {
        let (reference, name) =
            target(tx, scope, profile.provider(None).ok_or_else(unavailable)?).await?;
        (reference, name, None)
    };
    let shared_resistance = match (profile.shares_resistance, request.shared_resistance) {
        (true, Some(damage_type))
            if pinned_block.as_ref().is_some_and(|block| {
                rules::unconditional_resistances(block).contains(&damage_type)
            }) =>
        {
            Some(damage_type)
        }
        (true, _) => {
            return Err(Problem::bad(
                "Scegli una resistenza del blocco che il lanciatore può condividere.",
            ));
        }
        (false, Some(_)) => {
            return Err(Problem::bad(
                "Questa evocazione non condivide una resistenza.",
            ));
        }
        (false, None) => None,
    };
    if let Some(item) = &profile.item_activation {
        consume_action(tx, scope, s, index, item.action, request.recorded_action).await?;
    } else if request.recorded_action.is_some() {
        return Err(Problem::bad("L’azione è già contabilizzata nel lancio."));
    }
    let shared_turn = profile.initiative == Initiative::WithController;
    validate_initiative(s.enc.phase, profile.initiative, request.initiative_total)?;
    let owner_row = required(&s.enc.participants[index], "rowId")?;
    library::add_creatures_with_provider(
        tx,
        scope.campaign,
        scope.actor,
        &mut s.enc,
        vec![Seed {
            name,
            kind: "summon".into(),
            quantity: 1,
            max_hp: None,
            armor_class: None,
            speed_feet: None,
            group: None,
            controller: Some(source.caster),
            creator_binding: None,
            shared_turn,
            reference: Some(reference),
            visibility: Visibility::default(),
            notes: String::new(),
            creature_progression: None,
        }],
        source.cast_level,
        pinned_block,
    )
    .await?;
    let member = s
        .enc
        .participants
        .last_mut()
        .ok_or_else(Problem::internal)?;
    let participant = required(member, "id")?;
    let row = required(member, "rowId")?;
    member["summonId"] = json!(participant);
    if let Some(variant) = &source.variant_id {
        member["summonVariant"] = json!(variant);
    }
    if let Some(damage_type) = shared_resistance {
        member["sharedResistance"] = json!(damage_type);
    }
    member["summonPlacement"] = json!(placement.position);
    member["summoner"] = json!(source.caster);
    member["summonCanDismiss"] = json!(profile.dismiss_action.is_some());
    member["summonDurationMinutes"] = json!(profile.duration_minutes);
    if profile.initiative == Initiative::AfterController {
        member["initiativeFollows"] = json!(owner_row);
    }
    apply_variations(member, profile)?;
    if profile.initiative == Initiative::Independent {
        s.enc.row_mut(row)?.total = request.initiative_total;
        if request.initiative_total.is_some() {
            s.enc.sort();
        }
    }
    order_followers(&mut s.enc);
    sqlx::query(
        "INSERT INTO grimoria.combat_summons
        (id,campaign_id,encounter_id,creator_id,item_id,cast_id,concentration_id,source_release_id,
         source_entry_id,source_revision,profile,placement,expires_cycle)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
    .bind(participant)
    .bind(scope.campaign)
    .bind(s.enc.id)
    .bind(source.caster)
    .bind(source.item.as_ref().map(|i| i.id))
    .bind(source.cast)
    .bind(source.concentration)
    .bind(source.release)
    .bind(&source.reference.entry_id)
    .bind(source.reference.revision)
    .bind(DbJson(profile))
    .bind(DbJson(&placement))
    .bind(
        profile
            .duration_minutes
            .filter(|_| !profile.tracks_caster_duration())
            .map(|minutes| s.enc.cycle.max(1).saturating_add(minutes as i32 * 10)),
    )
    .execute(&mut **tx)
    .await?;
    if let Some(damage_type) = shared_resistance {
        effects::apply_summon_resistance(
            tx,
            scope.actor,
            effects::CastEffect {
                campaign: scope.campaign,
                character: source.caster,
                source: &source.reference,
                release: source.release,
                session: s.session,
                command: scope.cmd.ok_or_else(Problem::internal)?,
                duration: None,
                concentration: Some(source.concentration.ok_or_else(unavailable)?),
                whole_target_inside: false,
            },
            participant,
            damage_type,
            source.origin.unwrap_or(Origin::OrdinarySpell),
        )
        .await?;
    }
    if let Some(item) = source.item
        && profile
            .item_activation
            .as_ref()
            .is_some_and(|p| p.recover_at_dawn)
    {
        let mut runtime = item.runtime.clone();
        runtime["summonDawnPending"] = json!(true);
        save_item_state(tx, scope, &item, &runtime).await?;
    }
    let mut result =
        json!({"summonId":participant,"characterId":source.caster,"placement":placement});
    if let Some(damage_type) = shared_resistance {
        result["sharedResistance"] = json!(damage_type);
    }
    if holding_attested {
        result["heldAtTable"] = json!(true);
    }
    Ok(result)
}

fn validate_initiative(phase: Phase, initiative: Initiative, total: Option<i32>) -> Result<()> {
    if initiative == Initiative::Independent && phase == Phase::Running && total.is_none() {
        return Err(Problem::bad(
            "Indica il totale di iniziativa della creatura.",
        ));
    }
    if initiative != Initiative::Independent && total.is_some() {
        return Err(Problem::bad(
            "La creatura condivide l’iniziativa del controllore.",
        ));
    }
    Ok(())
}

pub(super) async fn create_phase(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    payload: &Value,
) -> Result<Value> {
    let request: PhaseCreation = decode(payload.clone())?;
    let parent = s
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(request.participant_id))
        .ok_or_else(Problem::missing)?;
    if !suppression::present(parent) {
        return Err(Problem::missing());
    }
    let source: Reference = decode(parent["reference"].clone())?;
    let owner_row = required(parent, "rowId")?;
    let controller = uid(parent, "controller");
    let declaration = creature_actions::take_phase_summon(parent)?;
    let mut positions = std::collections::BTreeSet::new();
    if request.placements.len() != declaration.variants.len()
        || request.placements.iter().any(|placement| {
            let position = placement.position.trim();
            !placement.unoccupied
                || !(1..=240).contains(&position.chars().count())
                || position.chars().any(char::is_control)
                || placement.distance_feet > declaration.range_feet
                || !positions.insert(position.to_lowercase())
        })
    {
        return Err(Problem::bad(
            "Attesta uno spazio distinto e libero per ogni creatura della fase.",
        ));
    }
    let (reference, _) = target(tx, scope, &declaration.stat_block).await?;
    let start = s.enc.participants.len();
    library::add_creatures(
        tx,
        scope.campaign,
        scope.actor,
        &mut s.enc,
        declaration
            .variants
            .iter()
            .map(|variant| Seed {
                name: variant.name.trim().to_owned(),
                kind: "summon".into(),
                quantity: 1,
                max_hp: None,
                armor_class: None,
                speed_feet: None,
                group: None,
                controller,
                creator_binding: None,
                shared_turn: false,
                reference: Some(reference.clone()),
                visibility: Visibility::default(),
                notes: String::new(),
                creature_progression: None,
            })
            .collect(),
    )
    .await?;
    let profile = Definition {
        version: 1,
        stat_block: Some(declaration.stat_block),
        variants: Vec::new(),
        initiative: Initiative::AfterController,
        max_active: None,
        recast: None,
        range_feet: declaration.range_feet,
        requires_visible_space: false,
        shares_resistance: false,
        ends_at_zero: false,
        ends_on_death: false,
        persists_between_encounters: false,
        duration_minutes: None,
        duration_anchor: None,
        dismiss_action: None,
        concentration_end: None,
        item_activation: None,
        variations: Default::default(),
    };
    let mut created = Vec::new();
    for ((member, variant), mut placement) in s.enc.participants[start..]
        .iter_mut()
        .zip(declaration.variants)
        .zip(request.placements)
    {
        let id = required(member, "id")?;
        placement.position = placement.position.trim().to_owned();
        let action = member["statBlock"]["actions"][variant.action_index].clone();
        if !action.is_object() {
            return Err(unavailable());
        }
        member["statBlock"]["actions"] = json!([action]);
        creature_actions::validate(member)?;
        member["summonId"] = json!(id);
        member["summonPlacement"] = json!(placement.position);
        member["summonCreatorParticipant"] = json!(request.participant_id);
        member["initiativeFollows"] = json!(owner_row);
        sqlx::query("INSERT INTO grimoria.combat_summons(id,campaign_id,encounter_id,creator_id,
            origin_participant_id,source_release_id,source_entry_id,source_revision,profile,placement)
            VALUES($1,$2,$3,$4,$4,$5,$6,$7,$8,$9)")
            .bind(id).bind(scope.campaign).bind(s.enc.id).bind(request.participant_id)
            .bind(source.release_id).bind(&source.entry_id).bind(source.revision)
            .bind(DbJson(&profile)).bind(DbJson(&placement)).execute(&mut **tx).await?;
        created.push(id);
    }
    order_followers(&mut s.enc);
    Ok(json!({"summonIds":created,"creatorParticipantId":request.participant_id}))
}

pub(super) async fn phase_control(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    parent: Uuid,
    controller: Option<Uuid>,
) -> Result<()> {
    for member in &mut s.enc.participants {
        if uid(member, "summonCreatorParticipant") == Some(parent)
            && uid(member, "controller") != controller
        {
            member["controller"] = json!(controller);
            rules::advance_action_revision(member)?;
            creature_focus::retire_checks(
                tx,
                scope.campaign,
                s.enc.id,
                required(member, "id")?,
                None,
            )
            .await?;
        }
    }
    Ok(())
}

fn apply_variations(member: &mut Value, profile: &Definition) -> Result<()> {
    let block = &mut member["statBlock"];
    let variation = &profile.variations;
    if let Some(kind) = &variation.creature_type {
        block["type"] = json!(kind);
    }
    if let Some(alignment) = &variation.alignment {
        block["alignment"] = json!(alignment);
    }
    if variation.shares_controller_languages {
        member["sharesControllerLanguages"] = json!(true);
    }
    for edit in &variation.action_descriptions {
        let row = member["statBlock"]["actions"]
            .get_mut(edit.index)
            .filter(|value| value.is_object())
            .ok_or_else(unavailable)?;
        row["description"] = json!(edit.description);
    }
    Ok(())
}

pub(super) fn order_followers(enc: &mut Encounter) {
    let links: Vec<_> = enc
        .participants
        .iter()
        .filter_map(|row| Some((uid(row, "rowId")?, uid(row, "initiativeFollows")?)))
        .collect();
    if links.is_empty() {
        return;
    }
    let mut followers = std::collections::BTreeMap::<Uuid, Vec<Row>>::new();
    for (row, owner) in links {
        let Some(total) = enc.rows.iter().find(|r| r.id == owner).map(|r| r.total) else {
            continue;
        };
        if let Some(index) = enc.rows.iter().position(|r| r.id == row) {
            let mut row = enc.rows.remove(index);
            row.total = total;
            followers.entry(owner).or_default().push(row);
        }
    }
    enc.rows = std::mem::take(&mut enc.rows)
        .into_iter()
        .flat_map(|row| {
            let rest = followers.remove(&row.id).unwrap_or_default();
            std::iter::once(row).chain(rest)
        })
        .collect();
}

async fn save_item_state(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    item: &Item,
    runtime: &Value,
) -> Result<()> {
    let owner: Uuid = sqlx::query_scalar(
        "UPDATE grimoria.inventory_items i SET runtime=$4, revision=i.revision+1 FROM grimoria.characters c
         WHERE i.campaign_id=$1 AND i.id=$2 AND i.revision=$3 AND c.id=i.character_id RETURNING c.account_id",
    ).bind(scope.campaign).bind(item.id).bind(item.revision).bind(runtime).fetch_one(&mut **tx).await?;
    game::changed_for_character(tx, scope.campaign, owner, "inventory.changed").await
}

pub(super) async fn item_change(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    kind: &str,
    body: &Value,
) -> Result<Value> {
    let input: ItemChange = decode(body.clone())?;
    participant_index(tx, scope, s, input.character_id).await?;
    options::require_module_tx(tx, scope.campaign, "character-builder").await?;
    let item = inventory::owned(
        tx,
        scope.campaign,
        input.character_id,
        input.item_id,
        input.item_revision,
    )
    .await?;
    let profile = item_profile(&item)?
        .and_then(|d| d.item_activation)
        .ok_or_else(unavailable)?;
    let mut runtime = item.runtime.clone();
    if kind == "attestSummonProperty" {
        let property = profile.instance_property.ok_or_else(unavailable)?;
        let present = input
            .property_present
            .filter(|_| input.occurrence.is_none())
            .ok_or_else(unavailable)?;
        runtime["summonProperty"] = if present {
            json!(property)
        } else {
            Value::Null
        };
    } else {
        let previous = runtime["summonDawnOccurrence"].as_u64().unwrap_or_default();
        let occurrence = input
            .occurrence
            .filter(|n| u64::from(*n) > previous)
            .ok_or_else(unavailable)?;
        if !profile.recover_at_dawn
            || runtime["summonDawnPending"] != true
            || input.property_present.is_some()
        {
            return Err(unavailable());
        }
        runtime["summonDawnPending"] = json!(false);
        runtime["summonDawnOccurrence"] = json!(occurrence);
    }
    save_item_state(tx, scope, &item, &runtime).await?;
    Ok(
        json!({"itemId":item.id,"propertyPresent":input.property_present,"dawnOccurrence":input.occurrence}),
    )
}

pub(super) async fn end(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    kind: &str,
    body: &Value,
) -> Result<Value> {
    let request: End = decode(body.clone())?;
    let member = s.enc.participant(request.summon_id)?;
    let owner = uid(member, "controller");
    if uid(member, "summonId") != Some(request.summon_id) {
        return Err(Problem::missing());
    }
    let (creator, DbJson(profile)): (Uuid, DbJson<Definition>) = sqlx::query_as(
        "SELECT creator_id,profile FROM grimoria.combat_summons WHERE encounter_id=$1 AND id=$2 AND ended_at IS NULL",
    ).bind(s.enc.id).bind(request.summon_id).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
    let reason = if kind == "dispelObjectForm" {
        if !scope.actor.is_dm
            || uid(member, "transformedObject").is_none()
            || request.participant_id != request.summon_id
            || request.elapsed_minutes.is_some()
            || request.recorded_action.is_some()
        {
            return Err(unavailable());
        }
        "dispelled"
    } else if kind == "dismissSummon" {
        if !suppression::present(member) {
            return Err(Problem::missing());
        }
        let index = participant_index(tx, scope, s, creator).await?;
        if uid(&s.enc.participants[index], "id") != Some(request.participant_id)
            || owner != Some(creator)
            || request.elapsed_minutes.is_some()
        {
            return Err(Problem::missing());
        }
        let action = profile.dismiss_action.ok_or_else(unavailable)?;
        consume_action(tx, scope, s, index, action, request.recorded_action).await?;
        "dismissed"
    } else {
        if !scope.actor.is_dm
            || request.recorded_action.is_some()
            || !profile
                .duration_minutes
                .zip(request.elapsed_minutes)
                .is_some_and(|(duration, elapsed)| elapsed >= duration)
        {
            return Err(unavailable());
        }
        "expired"
    };
    let caster_duration_expired = reason == "expired" && profile.tracks_caster_duration();
    retire(
        tx,
        scope,
        s,
        request.summon_id,
        reason,
        caster_duration_expired,
    )
    .await?;
    Ok(json!({"summonId":request.summon_id,"reason":reason}))
}

pub(super) async fn update_health(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    participant: Uuid,
) -> Result<()> {
    let member = s.enc.participant(participant)?;
    let dead = member["dead"] == true || member["life"] == "dead";
    if dead {
        phase_control(tx, scope, s, participant, None).await?;
    }
    let member = s.enc.participant(participant)?;
    if uid(member, "summonId").is_none() || (member["hp"] != 0 && !dead) {
        return Ok(());
    }
    let profile: DbJson<Definition> = sqlx::query_scalar(
        "SELECT profile FROM grimoria.combat_summons WHERE id=$1 AND ended_at IS NULL",
    )
    .bind(participant)
    .fetch_one(&mut **tx)
    .await?;
    let reason = if profile.ends_on_death && dead {
        "dead"
    } else if profile.ends_at_zero && member["hp"] == 0 {
        "zeroHitPoints"
    } else {
        return Ok(());
    };
    retire(tx, scope, s, participant, reason, false).await
}

async fn retire(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    participant: Uuid,
    reason: &str,
    caster_duration_expired: bool,
) -> Result<()> {
    despawn_focus(tx, scope, s, participant).await?;
    let focus: Option<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(
        "UPDATE grimoria.combat_summons SET ended_at=clock_timestamp(),end_reason=$3
        WHERE encounter_id=$1 AND id=$2 AND ended_at IS NULL
        RETURNING creator_id,
          CASE WHEN transformed_item_id IS NOT NULL OR $4 THEN concentration_id END,
          transformed_item_id IS NOT NULL",
    )
    .bind(s.enc.id)
    .bind(participant)
    .bind(reason)
    .bind(caster_duration_expired)
    .fetch_optional(&mut **tx)
    .await?;
    inventory::object_form::notify_returns(tx, scope.campaign, &[participant]).await?;
    if let Some((character, Some(id), object_form)) = focus {
        game::concentration::finish(
            tx,
            scope.actor,
            game::concentration::End {
                campaign: scope.campaign,
                character,
                id,
                session: Some(s.session),
                command: scope.cmd.ok_or_else(Problem::internal)?,
                reason: if object_form {
                    "targetEnded"
                } else {
                    "expired"
                },
                bump_caster: true,
            },
        )
        .await?;
    }
    reconcile(tx, scope.campaign, s).await
}

async fn despawn_focus(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    participant: Uuid,
) -> Result<()> {
    let context = s.context(scope);
    Box::pin(creature_focus::despawn(
        tx,
        &context,
        &mut s.enc.participants,
        participant,
    ))
    .await
}

pub(super) async fn conclude(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &mut Stored) -> Result<()> {
    // Creation and restoration persist a separate deadline only for finite summons
    // that do not use the caster's concentration clock.
    sqlx::query(
        "UPDATE grimoria.combat_summons SET parked_at=clock_timestamp(),
         remaining_rounds=CASE
           WHEN expires_cycle IS NOT NULL THEN GREATEST(expires_cycle-$2,0)
           WHEN profile->>'durationMinutes' IS NOT NULL AND concentration_id IS NOT NULL THEN
             (SELECT (focus.duration->>'roundsRemaining')::integer
              FROM grimoria.character_concentrations focus
              WHERE focus.campaign_id=combat_summons.campaign_id AND focus.id=combat_summons.concentration_id
                AND focus.character_id=combat_summons.creator_id AND focus.ended_at IS NULL) END,
         expires_cycle=NULL
         WHERE encounter_id=$1 AND ended_at IS NULL AND parked_at IS NULL
           AND profile->'persistsBetweenEncounters'='true'::jsonb",
    )
    .bind(s.enc.id)
    .bind(s.enc.cycle.max(1))
    .execute(&mut **tx)
    .await?;
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE grimoria.combat_summons SET ended_at=clock_timestamp(),end_reason='encounterClosed'
        WHERE encounter_id=$1 AND ended_at IS NULL AND parked_at IS NULL RETURNING id",
    )
    .bind(s.enc.id)
    .fetch_all(&mut **tx)
    .await?;
    settle_ended(tx, scope, s, ended).await
}

#[derive(sqlx::FromRow)]
struct Parked {
    encounter_id: Uuid,
    creator_id: Uuid,
    concentration_id: Option<Uuid>,
    profile: DbJson<Definition>,
    control_lost: bool,
    remaining_rounds: Option<i32>,
    object_form: bool,
}

async fn parked(tx: &mut Tx<'_>, campaign: Uuid, summon: Uuid) -> Result<Parked> {
    sqlx::query_as(
        "SELECT encounter_id,creator_id,concentration_id,profile,control_lost,remaining_rounds,
                transformed_item_id IS NOT NULL AS object_form
         FROM grimoria.combat_summons
         WHERE id=$1 AND campaign_id=$2 AND parked_at IS NOT NULL AND ended_at IS NULL FOR UPDATE",
    )
    .bind(summon)
    .bind(campaign)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

fn remaining(parked: &Parked, elapsed: Option<u32>) -> Result<Option<i32>> {
    match (parked.remaining_rounds, elapsed) {
        (Some(rounds), Some(minutes)) => Ok(Some(
            (i64::from(rounds) - i64::from(minutes) * 10).max(0) as i32,
        )),
        (None, None) => Ok(None),
        _ => Err(Problem::bad(
            "Attesta il tempo trascorso fra gli incontri quando previsto dalla fonte.",
        )),
    }
}

async fn end_parked_row(tx: &mut Tx<'_>, summon: Uuid, reason: &str) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.combat_summons SET parked_at=NULL, remaining_rounds=NULL,
         ended_at=clock_timestamp(), end_reason=$2 WHERE id=$1",
    )
    .bind(summon)
    .bind(reason)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn parked_encounter(tx: &mut Tx<'_>, campaign: Uuid, source: Uuid) -> Result<Stored> {
    load(tx, campaign, Some(source), false)
        .await?
        .filter(|s| s.enc.phase == Phase::Concluded)
        .ok_or_else(Problem::missing)
}

async fn retire_parked(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    saved: &Parked,
    summon: Uuid,
    reason: &str,
) -> Result<()> {
    let mut previous = parked_encounter(tx, scope.campaign, saved.encounter_id).await?;
    if reason == "dismissed"
        && (uid(previous.enc.participant(summon)?, "controller") != Some(saved.creator_id)
            || !projection::viewers(tx, scope.campaign)
                .await?
                .into_iter()
                .any(|viewer| viewer.character == saved.creator_id))
    {
        return Err(unavailable());
    }
    despawn_focus(tx, scope, &mut previous, summon).await?;
    end_parked_row(tx, summon, reason).await?;
    inventory::object_form::notify_returns(tx, scope.campaign, &[summon]).await?;
    if (saved.object_form || reason == "expired" && saved.profile.0.tracks_caster_duration())
        && let Some(id) = saved.concentration_id
    {
        let session = game::live_session(tx, scope.campaign).await?;
        game::concentration::finish(
            tx,
            scope.actor,
            game::concentration::End {
                campaign: scope.campaign,
                character: saved.creator_id,
                id,
                session,
                command: scope.cmd.ok_or_else(Problem::internal)?,
                reason: if saved.object_form {
                    "targetEnded"
                } else {
                    "expired"
                },
                bump_caster: true,
            },
        )
        .await?;
    }
    Ok(())
}

/// Called during successful spell confirmation while the campaign concentration
/// lease and any active encounter row are locked by the Magic command.
pub(in crate::platform) async fn confirm_recast(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    campaign: Uuid,
    cast: Uuid,
    command: Uuid,
) -> Result<()> {
    let replaced: Vec<(Option<Uuid>, bool)> = sqlx::query_as(include_str!("summons/recast.sql"))
        .bind(campaign)
        .bind(cast)
        .fetch_all(&mut **tx)
        .await?;
    if replaced.is_empty() {
        return Ok(());
    }
    let scope = Scope {
        campaign,
        actor,
        cmd: Some(command),
    };
    let mut active = Vec::new();
    for (id, is_parked) in replaced
        .into_iter()
        .filter_map(|(id, parked)| Some((id?, parked)))
    {
        if is_parked {
            let saved = parked(tx, campaign, id).await?;
            retire_parked(tx, &scope, &saved, id, "replaced").await?;
        } else {
            active.push(id);
        }
    }
    if !active.is_empty() {
        let mut stored = load(tx, campaign, None, false)
            .await?
            .ok_or_else(Problem::internal)?;
        let before = stored.clone();
        for id in active {
            retire(tx, &scope, &mut stored, id, "replaced", false).await?;
        }
        grapples::reconcile(tx, &scope, &mut stored).await?;
        stored.persist(tx).await?;
        projection::notify(tx, campaign, Some(&before), Some(&stored)).await?;
    } else {
        events::changed_for_dms(tx, campaign, "combat.summons").await?;
    }
    Ok(())
}

pub(super) async fn end_parked(tx: &mut Tx<'_>, scope: &Scope<'_>, body: &Value) -> Result<Value> {
    let input: ParkedEnd = decode(body.clone())?;
    let saved = parked(tx, scope.campaign, input.summon_id).await?;
    let profile = &saved.profile.0;
    let elapsed = input.elapsed_minutes;
    match input.outcome.as_str() {
        "expired" if remaining(&saved, elapsed)? == Some(0) => {}
        "dead" if elapsed.is_none() && profile.ends_on_death => {}
        "zeroHitPoints" if elapsed.is_none() && profile.ends_at_zero => {}
        "dispelled" if elapsed.is_none() && saved.object_form => {}
        "dismissed"
            if elapsed.is_none() && !saved.control_lost && profile.dismiss_action.is_some() => {}
        _ => return Err(unavailable()),
    }
    retire_parked(tx, scope, &saved, input.summon_id, &input.outcome).await?;
    Ok(json!({"summonId":input.summon_id,"reason":input.outcome}))
}

pub(super) async fn restore(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    body: &Value,
) -> Result<Value> {
    let input: Restore = decode(body.clone())?;
    let saved = parked(tx, scope.campaign, input.summon_id).await?;
    let remaining = remaining(&saved, input.elapsed_minutes)?;
    if remaining == Some(0) {
        retire_parked(tx, scope, &saved, input.summon_id, "expired").await?;
        return Ok(json!({"summonId":input.summon_id,"reason":"expired"}));
    }
    let profile = &saved.profile.0;
    validate_initiative(s.enc.phase, profile.initiative, input.initiative_total)?;
    let position = input.position.trim();
    if !input.unoccupied
        || !(1..=240).contains(&position.chars().count())
        || position.chars().any(char::is_control)
        || s.enc.participants.len() >= 150
    {
        return Err(Problem::bad(
            "Attesta una posizione libera per riprendere l’evocazione.",
        ));
    }
    let previous = parked_encounter(tx, scope.campaign, saved.encounter_id).await?;
    let mut member = previous.enc.participant(input.summon_id)?.clone();
    if member["dead"] == true || (profile.ends_at_zero && member["hp"] == 0) {
        return Err(unavailable());
    }
    crate::platform::catalog::provenance::ensure_snapshot(tx, scope.campaign, &member).await?;
    let owner_index = enrolled_participant_index(tx, scope, s, saved.creator_id).await?;
    let owner_row = owner_index
        .map(|index| required(&s.enc.participants[index], "rowId"))
        .transpose()?;
    if profile.tracks_caster_duration() {
        let caster = required(
            &s.enc.participants[owner_index.ok_or_else(unavailable)?],
            "id",
        )?;
        game::concentration::bind_summon_duration(
            tx,
            scope.campaign,
            saved.creator_id,
            saved.concentration_id.ok_or_else(unavailable)?,
            s.enc.id,
            caster,
            s.enc.phase == Phase::Running && s.is_acting(caster),
            input.elapsed_minutes.ok_or_else(unavailable)?,
        )
        .await?;
    }
    if owner_row.is_none() && profile.initiative != Initiative::Independent {
        return Err(unavailable());
    }
    let shared = owner_row.filter(|_| profile.initiative == Initiative::WithController);
    let row = shared.unwrap_or_else(Uuid::new_v4);
    let controller = (!saved.control_lost
        && owner_row.is_some()
        && uid(&member, "controller") == Some(saved.creator_id))
    .then_some(saved.creator_id);
    library::reset_returning_creature(&mut member, row, controller)?;
    member["initiativeFollows"] =
        json!(owner_row.filter(|_| profile.initiative == Initiative::AfterController));
    member["summonPlacement"] = json!(position);
    member
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove("magicSuppressedSummon");
    if saved.object_form {
        suppression::reset_position(&mut member)?;
    }
    if shared.is_some() {
        s.enc.row_mut(row)?.members.push(input.summon_id);
    } else {
        s.enc.rows.push(Row {
            id: row,
            name: member["name"]
                .as_str()
                .ok_or_else(Problem::missing)?
                .to_owned(),
            total: input.initiative_total,
            members: vec![input.summon_id],
        });
        if input.initiative_total.is_some() {
            s.enc.sort();
        }
    }
    sqlx::query("INSERT INTO grimoria.combat_creature_returns(source_encounter_id,participant_id,encounter_id)
        VALUES($1,$2,$3)").bind(saved.encounter_id).bind(input.summon_id).bind(s.enc.id).execute(&mut **tx).await?;
    sqlx::query(
        "UPDATE grimoria.combat_summons SET encounter_id=$2, parked_at=NULL,
         remaining_rounds=NULL, expires_cycle=$3 WHERE id=$1",
    )
    .bind(input.summon_id)
    .bind(s.enc.id)
    .bind(
        remaining
            .filter(|_| !profile.tracks_caster_duration())
            .map(|rounds| s.enc.cycle.max(1).saturating_add(rounds)),
    )
    .execute(&mut **tx)
    .await?;
    creature_focus::reconcile_return(tx, &mut member, scope.campaign, s.enc.id).await?;
    s.enc.participants.push(member);
    order_followers(&mut s.enc);
    spell_effects::reconcile(tx, scope.campaign, s).await?;
    suppression::reconcile(tx, scope.campaign, s).await?;
    if saved.object_form
        && shared.is_some()
        && controller.is_some()
        && let Some(index) = owner_index
    {
        let caster = required(&s.enc.participants[index], "id")?;
        turns::join_current(tx, scope, s, caster, input.summon_id).await?;
    }
    Ok(
        json!({"summonId":input.summon_id,"sourceEncounterId":saved.encounter_id,
        "position":position,"elapsedMinutes":input.elapsed_minutes}),
    )
}

pub(super) async fn expire_cycle(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &mut Stored) -> Result<()> {
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE grimoria.combat_summons SET ended_at=clock_timestamp(),end_reason='expired'
        WHERE encounter_id=$1 AND expires_cycle<=$2 AND ended_at IS NULL RETURNING id",
    )
    .bind(s.enc.id)
    .bind(s.enc.cycle)
    .fetch_all(&mut **tx)
    .await?;
    settle_ended(tx, scope, s, ended).await
}

async fn settle_ended(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    ended: Vec<Uuid>,
) -> Result<()> {
    for id in ended {
        despawn_focus(tx, scope, s, id).await?;
    }
    reconcile(tx, scope.campaign, s).await
}

pub(super) async fn concentration_ended(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    end: &game::concentration::End,
) -> Result<()> {
    let campaign = end.campaign;
    let concentration = end.id;
    let expired = end.reason == "expired";
    let linked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_summons
         WHERE campaign_id=$1 AND concentration_id=$2 AND ended_at IS NULL AND NOT control_lost)",
    )
    .bind(campaign)
    .bind(concentration)
    .fetch_one(&mut **tx)
    .await?;
    if !linked {
        return Ok(());
    }
    let mut current = load(tx, campaign, None, false).await?;
    let before = current.clone();
    let scope = Scope {
        campaign,
        actor,
        cmd: Some(end.command),
    };
    let parked: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id,encounter_id FROM grimoria.combat_summons
         WHERE campaign_id=$1 AND concentration_id=$2 AND ended_at IS NULL
           AND NOT control_lost AND parked_at IS NOT NULL
           AND ($3 OR profile->>'concentrationEnd'='dismiss')",
    )
    .bind(campaign)
    .bind(concentration)
    .bind(expired)
    .fetch_all(&mut **tx)
    .await?;
    for (id, encounter) in parked {
        let mut previous = parked_encounter(tx, campaign, encounter).await?;
        despawn_focus(tx, &scope, &mut previous, id).await?;
    }
    let changes: Vec<(Uuid,bool)> = sqlx::query_as(
        "UPDATE grimoria.combat_summons SET
         ended_at=CASE WHEN $3 OR profile->>'concentrationEnd'='dismiss' THEN clock_timestamp() END,
         end_reason=CASE WHEN $3 OR profile->>'concentrationEnd'='dismiss' THEN 'concentration' END,
         parked_at=CASE WHEN $3 OR profile->>'concentrationEnd'='dismiss' THEN NULL ELSE parked_at END,
         remaining_rounds=CASE WHEN $3 OR profile->>'concentrationEnd'='dismiss' THEN NULL ELSE remaining_rounds END,
         control_lost=NOT $3 AND profile->>'concentrationEnd'='loseControl'
         WHERE campaign_id=$1 AND concentration_id=$2 AND ended_at IS NULL AND NOT control_lost
            AND ($3 OR profile->>'concentrationEnd'<>'keepControl') RETURNING id,ended_at IS NOT NULL",
    )
    .bind(campaign)
    .bind(concentration)
    .bind(expired)
    .fetch_all(&mut **tx).await?;
    let returned = changes
        .iter()
        .filter_map(|(id, ended)| ended.then_some(*id))
        .collect::<Vec<_>>();
    if !returned.is_empty() {
        inventory::object_form::notify_returns(tx, campaign, &returned).await?;
    }
    if !changes.is_empty() {
        if let Some(stored) = current.as_mut() {
            let mut ended = Vec::new();
            for (id, gone) in changes
                .into_iter()
                .filter(|(id, _)| stored.enc.participant(*id).is_ok())
            {
                if gone {
                    ended.push(id);
                } else {
                    creature_focus::retire_checks(tx, campaign, stored.enc.id, id, None).await?;
                }
            }
            settle_ended(tx, &scope, stored, ended).await?;
        }
        projection::notify(tx, campaign, before.as_ref(), current.as_ref()).await?;
    }
    Ok(())
}

pub(super) async fn reconcile(tx: &mut Tx<'_>, campaign: Uuid, s: &mut Stored) -> Result<()> {
    let ids: Vec<_> = s
        .enc
        .participants
        .iter()
        .filter_map(|p| uid(p, "summonId"))
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let updated: Vec<(Uuid, bool, bool)> = sqlx::query_as(
        "SELECT id, ended_at IS NOT NULL, control_lost FROM grimoria.combat_summons
         WHERE campaign_id=$1 AND encounter_id=$2 AND id=ANY($3) AND (ended_at IS NOT NULL OR control_lost)",
    ).bind(campaign).bind(s.enc.id).bind(ids).fetch_all(&mut **tx).await?;
    let mut changed = false;
    for (id, ended, lost) in updated {
        if ended {
            changed = true;
            s.enc.participants.retain(|p| uid(p, "id") != Some(id));
            s.enc.turn_members.retain(|pid| *pid != id);
            help::remove(&mut s.enc, id);
            for row in &mut s.enc.rows {
                row.members.retain(|pid| *pid != id);
            }
            retain_live_rows(&mut s.enc);
        } else if lost
            && let Some(p) = s
                .enc
                .participants
                .iter_mut()
                .find(|p| uid(p, "id") == Some(id) && p["summonControlLost"] != true)
        {
            rules::advance_action_revision(p)?;
            changed = true;
            p["controller"] = Value::Null;
            p["summonCanDismiss"] = json!(false);
            p["summonControlLost"] = json!(true);
            if uid(p, "transformedObject").is_some() {
                p["initiativeFollows"] = Value::Null;
            }
        }
    }
    if changed {
        s.revision = s.revision.checked_add(1).ok_or_else(Problem::internal)?;
    }
    Ok(())
}

pub(super) fn retain_live_rows(enc: &mut Encounter) {
    enc.rows
        .retain(|r| !r.members.is_empty() || enc.current_row == Some(r.id));
}

pub(super) async fn options(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin_mechanics(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::missing());
    }
    let active = load(&mut tx, campaign, None, false).await?;
    let scope = Scope {
        campaign,
        actor: &actor,
        cmd: None,
    };
    let mut items = Vec::new();
    if let Some(s) = &active
        && options::module_available_tx(&mut tx, campaign, "character-builder").await?
    {
        for viewer in projection::viewers(&mut tx, campaign)
            .await?
            .into_iter()
            .filter(|v| projection::enrolled(s, v))
        {
            for item in inventory::items(&mut tx, campaign, viewer.character).await? {
                let Some(profile) = item_profile(&item)? else {
                    continue;
                };
                let Some(activation) = &profile.item_activation else {
                    continue;
                };
                let provider = item_binding(&mut tx, &scope, &item, &profile)
                    .await?
                    .map(|binding| binding.provider.0);
                let holding = if activation.requires_held {
                    Some(active_item_holding(&mut tx, campaign, s.enc.id, &item).await?)
                } else {
                    None
                };
                let ready = provider.is_some()
                    && holding != Some(Holding::Released)
                    && item_ready(&item, &profile)
                    && equipment::meets_stored_requirement(&mut tx, campaign, &actor, &item)
                        .await?;
                let view = inventory::view_item(&mut tx, campaign, &actor, &item).await?;
                items.push(json!({"characterId":viewer.character,"itemId":item.id,"itemRevision":item.revision,
                "name":view["name"],"ready":ready,"provider":provider,"holding":holding,"rangeFeet":profile.range_feet,
                "initiative":profile.initiative,"requiresVisibleSpace":profile.requires_visible_space,"dawnPending":item.runtime["summonDawnPending"] == true,
                "dawnOccurrence":item.runtime["summonDawnOccurrence"],"requiresProperty":activation.instance_property.is_some(),
                "propertyPresent":activation.instance_property.as_ref().is_some_and(|key| item.runtime["summonProperty"] == *key)}));
            }
        }
    }
    let active_casts = if let Some(s) = &active {
        casts(&mut tx, &scope, s, None).await?
    } else {
        vec![]
    };
    let mut casts = Vec::new();
    for cast in active_casts {
        let variant = cast
            .profile
            .variants
            .iter()
            .find(|variant| Some(variant.id.as_str()) == cast.variant_id.as_deref());
        let mut view = json!({"castId":cast.id,"castRevision":cast.revision,"characterId":cast.character_id,
            "name":cast.name,"rangeFeet":cast.profile.range_feet,"initiative":cast.profile.initiative,
            "variantName":variant.map(|row| &row.name),"requiresVisibleSpace":cast.profile.requires_visible_space});
        if cast.profile.shares_resistance {
            let Some(variant) = variant else { continue };
            let Some(provider) = variant_providers(
                &mut tx,
                campaign,
                cast.release_id,
                std::slice::from_ref(variant),
            )
            .await?
            .pop() else {
                continue;
            };
            let allowed = rules::unconditional_resistances(&provider.stat_block);
            if allowed.is_empty() {
                continue;
            }
            view["sharedResistanceTypes"] = json!(allowed);
        }
        casts.push(view);
    }
    let parked: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('summonId',s.id,'characterId',s.creator_id,
                'name',member->'name','initiative',s.profile->'initiative',
                'remainingRounds',s.remaining_rounds,
                'canDismiss',NOT s.control_lost AND member->>'controller'=s.creator_id::text
                  AND s.profile->>'dismissAction' IS NOT NULL,
                'endsAtZero',COALESCE((s.profile->>'endsAtZero')::boolean,false),
                'objectForm',s.transformed_item_id IS NOT NULL,
                'endsOnDeath',COALESCE((s.profile->>'endsOnDeath')::boolean,false))
         FROM grimoria.combat_summons s JOIN grimoria.combat_encounters c ON c.id=s.encounter_id
         CROSS JOIN LATERAL jsonb_array_elements(c.state->'participants') AS member
         WHERE s.campaign_id=$1 AND s.ended_at IS NULL AND s.parked_at IS NOT NULL AND member->>'id'=s.id::text
         ORDER BY s.parked_at,s.id",
    ).bind(campaign).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"items":items,"casts":casts,"parked":parked})))
}
