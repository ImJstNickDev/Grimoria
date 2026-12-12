//! Spell recognition spends the observer's economy and links a private physical check.
use super::*;
use crate::platform::{game::{enroll, require_session}, narrative_rolls};

const PATH: &str = "/api/v1/campaigns/{campaign}/characters/{character}/magic/spell-recognition";
const REQUESTED: &str = "magic.spell_recognition.requested";
const RESOLVED: &str = "magic.spell_recognition.resolved";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(PATH, get(options).post(open))
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/magic/spell-recognition/{roll}",
            post(resolve),
        )
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ClassAdvantage {
    SameCastingClass,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    version: u8,
    ability: grimoria_compendium::builder::Ability,
    skill: String,
    base_dc: u8,
    advantage: ClassAdvantage,
}

impl Profile {
    fn dc(&self, level: u8) -> Result<i32> {
        if self.version != 1 || self.ability.key() != "int" || self.skill != "arcana"
            || !(1..=30).contains(&self.base_dc) || level > 9
        {
            return Err(Problem::conflict("La fonte della prova non è valida."));
        }
        Ok(i32::from(self.base_dc) + i32::from(level))
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    DuringCasting,
    AfterEffect,
}

impl Phase {
    fn pool(self) -> &'static str {
        match self {
            Self::DuringCasting => "reaction",
            Self::AfterEffect => "action",
        }
    }

    fn accepts(self, status: &str) -> bool {
        match self {
            Self::DuringCasting => matches!(status, "announced" | "casting"),
            Self::AfterEffect => matches!(status, "confirmed" | "resolved"),
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Component {
    Verbal,
    Somatic,
    Material,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
enum Origin {
    Tracked { cast_id: Uuid, revision: i32 },
    Table {
        spell: EntryRef,
        level: u8,
        casting_class: Option<EntryRef>,
        other_caster: bool,
        perceived_component: Option<Component>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Open {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    expected_sheet_revision: i32,
    expected_encounter: Option<(Uuid, i32)>,
    action: EntryRef,
    phase: Phase,
    origin: Origin,
    observed_casting: bool,
    observed_effect: bool,
    table_cost_available: bool,
}

struct Evidence {
    spell: EntryRef,
    level: u8,
    casting_class: Option<CastingClass>,
    caster: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct CastingClass {
    release_id: Uuid,
    reference: DbJson<EntryRef>,
}

#[derive(sqlx::FromRow)]
struct TrackedCast {
    character_id: Uuid,
    status: String,
    selection: DbJson<Selection>,
    preview: Value,
    encounter_id: Option<Uuid>,
    turn_number: Option<i32>,
}

fn checks_perception(phase: Phase, casting: bool, effect: bool) -> bool {
    match phase {
        Phase::DuringCasting => casting,
        Phase::AfterEffect => effect,
    }
}

async fn options(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_module_tx(&mut tx, campaign, "compendium").await?;
    require_module_tx(&mut tx, campaign, "rtdungeon").await?;
    let combat = AbilityCombat::read(&mut tx, campaign, character, &actor, false).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let sources: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('name',l.summary->>'name','reference',jsonb_build_object(
           'packId',e.pack_id,'packVersion',e.version,'entryId',e.entry_id,'revision',e.revision))
         FROM grimoria.campaign_catalog_entries e
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
             COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) l
         WHERE e.campaign_id=$1 AND e.kind='action' AND e.entry #> '{data,spellRecognition}' IS NOT NULL
         ORDER BY l.summary->>'name',e.entry_id",
    ).bind(campaign).bind(actor.account_id).fetch_all(&mut *tx).await?;
    let session = live_session(&mut tx, campaign).await?;
    let tracked = running_encounter(&mut tx, campaign, session).await?;
    tx.commit().await?;
    Ok(Json(json!({"sources":sources,"sessionId":session,"sheetRevision":sheet.revision,
        "membershipEpoch":actor.membership_epoch,"recordedCombat":tracked,
        "encounter":combat.as_ref().map(AbilityCombat::encounter_version)})))
}

async fn running_encounter(tx: &mut Tx<'_>, campaign: Uuid, session: Option<Uuid>) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_encounters
         WHERE campaign_id=$1 AND session_id=$2 AND ended_at IS NULL AND state->>'phase'='running')",
    ).bind(campaign).bind(session).fetch_one(&mut **tx).await?)
}

async fn current_entry(tx: &mut Tx<'_>, campaign: Uuid, source: &EntryRef, kind: &str) -> Result<Value> {
    sqlx::query_scalar(
        "SELECT entry->'data' FROM grimoria.campaign_catalog_entries
         WHERE campaign_id=$1 AND kind=$2 AND (pack_id,version,entry_id,revision)=($3,$4,$5,$6)",
    ).bind(campaign).bind(kind).bind(&source.pack_id).bind(&source.pack_version)
        .bind(&source.entry_id).bind(source.revision).fetch_optional(&mut **tx).await?
        .ok_or_else(Problem::missing)
}

fn has_casting_component(components: &Value) -> bool {
    components["verbal"] == true || components["somatic"] == true || !components["material"].is_null()
}

async fn tracked_class(tx: &mut Tx<'_>, campaign: Uuid, choice: &Selection) -> Result<Option<CastingClass>> {
    if !matches!(choice.mode, Mode::Cantrip | Mode::Ritual | Mode::Slot | Mode::Pact) {
        return Ok(None);
    }
    let source = &choice.source;
    let rows = sqlx::query_as::<_, CastingClass>(include_str!("recognition_casting_class.sql"))
        .bind(campaign).bind(&source.pack_id).bind(&source.pack_version).bind(&source.entry_id).bind(source.revision)
        .fetch_all(&mut **tx).await?;
    if rows.len() == 1 {
        Ok(rows.into_iter().next())
    } else {
        Ok(None)
    }
}

async fn table_class(tx: &mut Tx<'_>, campaign: Uuid, class: &EntryRef) -> Result<CastingClass> {
    let release_id = sqlx::query_scalar(
        "SELECT release_id FROM grimoria.campaign_catalog_entries
         WHERE campaign_id=$1 AND kind='class' AND (pack_id,version,entry_id,revision)=($2,$3,$4,$5)",
    ).bind(campaign).bind(&class.pack_id).bind(&class.pack_version).bind(&class.entry_id).bind(class.revision)
        .fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
    Ok(CastingClass { release_id, reference: DbJson(class.clone()) })
}

async fn same_casting_class(tx: &mut Tx<'_>, campaign: Uuid, observer: &LockedSheet, facts: &Evidence) -> Result<bool> {
    let Some(class) = &facts.casting_class else {
        return Ok(false);
    };
    let held_classes: Vec<_> = resources::rows(&observer.build["classes"]).filter_map(resources::read_reference).collect();
    if held_classes.is_empty() {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(include_str!("recognition_class_membership.sql"))
        .bind(campaign).bind(observer.character_id).bind(facts.caster).bind(class.release_id)
        .bind(&class.reference.0.entry_id).bind(DbJson(held_classes))
        .fetch_one(&mut **tx).await?)
}

async fn evidence(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    observer: Uuid,
    input: &Open,
    combat: Option<&AbilityCombat>,
) -> Result<Evidence> {
    match &input.origin {
        Origin::Tracked { cast_id, revision } => {
            let cast: TrackedCast = sqlx::query_as(
                "SELECT character_id,status,selection,preview,encounter_id,turn_number FROM grimoria.magic_casts
                 WHERE (campaign_id,session_id,id,revision)=($1,$2,$3,$4) AND character_id<>$5 FOR SHARE",
            ).bind(campaign).bind(input.expected_session_id).bind(cast_id).bind(revision)
                .bind(observer).fetch_optional(&mut **tx).await?.ok_or_else(stale)?;
            if !input.phase.accepts(&cast.status) {
                return Err(stale());
            }
            if input.phase == Phase::DuringCasting {
                let boundary = combat.and_then(AbilityCombat::casting_boundary);
                let completion = &cast.preview["completionBoundary"];
                let cast_boundary = cast.encounter_id.zip(cast.turn_number);
                let same_visit = boundary == cast_boundary || boundary.is_some_and(|(encounter, visit)| {
                    completion["encounterId"] == encounter.to_string() && completion["turnNumber"] == visit
                });
                let still_casting = cast.status == "casting" && boundary.map(|(id, _)| id) == cast.encounter_id;
                if (!same_visit && !still_casting) || !has_casting_component(&cast.preview["option"]["components"]) {
                    return Err(Problem::conflict("La finestra del lancio percepibile non è disponibile."));
                }
            }
            let level = cast.preview["option"]["effectiveLevel"].as_u64()
                .and_then(|level| u8::try_from(level).ok()).filter(|level| *level <= 9)
                .ok_or_else(|| Problem::conflict("Il livello effettivo del lancio non è disponibile."))?;
            let casting_class = tracked_class(tx, campaign, &cast.selection.0).await?;
            Ok(Evidence { spell: cast.selection.0.spell, level, casting_class, caster: Some(cast.character_id) })
        }
        Origin::Table { spell, level, casting_class, other_caster, perceived_component } => {
            let definition = current_entry(tx, campaign, spell, "spell").await?;
            let base = definition["level"].as_u64().ok_or_else(Problem::missing)?;
            if !other_caster || *level > 9 || u64::from(*level) < base || (base == 0 && *level != 0)
                || input.observed_casting && perceived_component.is_none()
            {
                return Err(Problem::bad("Controlla il lancio al tavolo, le componenti percepite e il livello effettivo."));
            }
            let casting_class = if let Some(class) = casting_class {
                Some(table_class(tx, campaign, class).await?)
            } else {
                None
            };
            Ok(Evidence { spell: spell.clone(), level: *level, casting_class, caster: None })
        }
    }
}

async fn open(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Open>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_module_tx(&mut tx, campaign, "compendium").await?;
    require_module_tx(&mut tx, campaign, "rtdungeon").await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    concentration::lock(&mut tx, campaign).await?;
    let mut combat = AbilityCombat::read(&mut tx, campaign, character, &actor, true).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, true).await?;
    let meta = CommandMeta { protocol_version: input.protocol_version, command_id: input.command_id };
    if let Some(receipt) = reserve(&mut tx, campaign, &actor, &meta, REQUESTED, &(character, &input)).await? {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    if sheet.revision != input.expected_sheet_revision
        || input.expected_encounter != combat.as_ref().map(AbilityCombat::encounter_version)
    {
        return Err(stale());
    }
    let owner = enroll(&mut tx, campaign, sheet.account_id, false).await?;
    let access = sheet.playable(&mut tx).await?;
    policy::authorize(&mut tx, campaign, &owner, &access,
        policy::Action::Runtime(RuntimeAction::ActivateAbility), Some(session)).await?;
    if !checks_perception(input.phase, input.observed_casting, input.observed_effect) {
        return Err(Problem::bad("Conferma ciò che il personaggio ha percepito nella finestra scelta."));
    }
    let definition = current_entry(&mut tx, campaign, &input.action, "action").await?;
    let profile: Profile = serde_json::from_value(definition["spellRecognition"].clone())
        .map_err(|_| Problem::missing())?;
    let facts = evidence(&mut tx, campaign, character, &input, combat.as_ref()).await?;
    let dc = profile.dc(facts.level)?;
    let same_class = match profile.advantage {
        ClassAdvantage::SameCastingClass => same_casting_class(&mut tx, campaign, &sheet, &facts).await?,
    };
    let running = running_encounter(&mut tx, campaign, Some(session)).await?;
    let payment = if running {
        let window = combat.as_mut().filter(|window| window.live_boundary(session)).ok_or_else(stale)?;
        window.pay_ability(&mut tx, campaign, &owner, input.phase.pool(), true).await?
    } else if input.table_cost_available {
        json!({"pool":input.phase.pool(),"attested":true})
    } else {
        return Err(Problem::bad("Conferma la disponibilità dell’azione o reazione al tavolo."));
    };
    let roll = narrative_rolls::request_spell_recognition(&mut tx, campaign, &actor, character,
        &profile.skill, dc, same_class).await?;
    record_event(&mut tx, campaign, &actor, GameEvent {
        kind: REQUESTED, session_id: Some(session), character_id: Some(character), command_id: Some(meta.command_id),
        before: Value::Null,
        after: json!({"_dmDetails":true,"rollId":roll,"action":input.action,"origin":input.origin,
            "phase":input.phase,"observedCasting":input.observed_casting,"observedEffect":input.observed_effect,
            "spell":facts.spell,"effectiveLevel":facts.level,"castingClass":facts.casting_class.map(|class| class.reference.0),
            "sameCastingClass":same_class,"dc":dc,"payment":payment}),
        disclosure: None,
    }).await?;
    let receipt = json!({"rollId":roll,"dc":dc,"sameCastingClass":same_class});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolve {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    expected_revision: i32,
}

async fn resolve(
    State(db): State<PgPool>,
    Path((campaign, character, roll)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Resolve>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_module_tx(&mut tx, campaign, "rtdungeon").await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    let (owner, revision, status, total, dc, spell): (Uuid, i32, String, Option<i32>, i32, DbJson<EntryRef>) = sqlx::query_as(
        "SELECT t.account_id,t.revision,t.status,t.total,r.dc,e.after_state->'spell'
         FROM grimoria.narrative_roll_targets t
         JOIN grimoria.narrative_rolls r ON (r.campaign_id,r.id)=(t.campaign_id,t.roll_id)
         JOIN grimoria.game_events e ON (e.campaign_id,e.session_id,e.character_id)=(t.campaign_id,r.session_id,t.character_id)
              AND e.kind=$5 AND e.after_state->>'rollId'=r.id::text
         JOIN grimoria.characters c ON (c.campaign_id,c.id,c.account_id)=(t.campaign_id,t.character_id,t.account_id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id,m.joined_at)=(t.campaign_id,t.account_id,t.joined_at)
         JOIN grimoria.accounts a ON a.id=t.account_id AND NOT a.suspended
         WHERE (t.campaign_id,r.session_id,t.character_id,t.roll_id)=($1,$2,$3,$4)
           AND c.status='active' AND m.role='player' AND m.revoked_at IS NULL
           AND r.kind='skill' AND r.stat='skill.arcana' AND NOT r.public_dc
         FOR UPDATE OF t",
    ).bind(campaign).bind(session).bind(character).bind(roll).bind(REQUESTED)
        .fetch_optional(&mut *tx).await?.ok_or_else(Problem::missing)?;
    let meta = CommandMeta { protocol_version: input.protocol_version, command_id: input.command_id };
    if let Some(receipt) = reserve(&mut tx, campaign, &actor, &meta, RESOLVED, &(character, roll, &input)).await? {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    if revision != input.expected_revision || status != "answered" || settled(&mut tx, campaign, character, roll).await? {
        return Err(stale());
    }
    let total = total.ok_or_else(stale)?;
    let success = total >= dc;
    record_event(&mut tx, campaign, &actor, GameEvent {
        kind: RESOLVED, session_id: Some(session), character_id: Some(character), command_id: Some(meta.command_id),
        before: Value::Null,
        after: json!({"_dmDetails":true,"rollId":roll,"rollRevision":revision,"dc":dc,
            "total":total,"success":success,"spell":spell.0}),
        disclosure: None,
    }).await?;
    let receipt = json!({"rollId":roll,"success":success});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    crate::platform::narrative::changed(&mut tx, campaign, &[owner], "narrative.rolls").await?;
    tx.commit().await?;
    Ok(Json(receipt))
}

pub(in crate::platform) async fn settled(
    tx: &mut Tx<'_>, campaign: Uuid, character: Uuid, roll: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.game_events
         WHERE campaign_id=$1 AND character_id=$2 AND kind=$3 AND after_state->>'rollId'=$4)",
    ).bind(campaign).bind(character).bind(RESOLVED).bind(roll.to_string()).fetch_one(&mut **tx).await?)
}

pub(in crate::platform) async fn project(
    tx: &mut Tx<'_>, campaign: Uuid, actor: &GameActor, rolls: &mut [Value],
) -> Result<()> {
    let ids: Vec<_> = rolls.iter().filter(|roll| roll["stat"] == "skill.arcana")
        .filter_map(|roll| roll["id"].as_str()).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let catalogue = actor.is_dm || crate::platform::options::module_available_tx(tx, campaign, "compendium").await?;
    let fields: BTreeMap<String, Option<Value>> = sqlx::query_as::<_, (String, Option<Value>)>(include_str!("recognition_projection.sql"))
        .bind(campaign).bind(actor.is_dm).bind(actor.account_id).bind(actor.joined_at)
        .bind(ids).bind(REQUESTED).bind(RESOLVED).bind(live_session(tx, campaign).await?)
        .fetch_all(&mut **tx).await?.into_iter().collect();
    for roll in rolls {
        if let Some(projected) = roll["id"].as_str().and_then(|id| fields.get(id)) {
            if !actor.is_dm && roll["recipients"][0]["mode"].is_string() {
                roll["mode"] = roll["recipients"][0]["mode"].clone();
            }
            if let Some(details) = projected.as_ref().filter(|_| catalogue) {
                roll["spellRecognition"] = details.clone();
            }
        }
    }
    Ok(())
}
