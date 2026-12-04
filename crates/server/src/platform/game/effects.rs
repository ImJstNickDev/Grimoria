use std::collections::BTreeSet;

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use grimoria_compendium::{
    builder::{Contribution, EntryRef, ModifierOperation, RuntimeStatistics},
    hit_points::{Applicability, DamageType, Defense, DefenseKind},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as DbJson};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, Tx, begin_mechanics, changed_for_character, complete,
    live_session, record_event, require_enrollment, require_session, reserve,
};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, append_history, pin_reference, sheet_references},
    options::require_module_tx,
};

pub(in crate::platform) mod combat;
mod conditions;
mod declarative;
use declarative::StackKey;
pub(in crate::platform) use declarative::{
    activation_incapacitated, active_activations, attach_activation, end_activation,
};
use grimoria_compendium::rules::Definition;
pub(in crate::platform) mod timing;
use conditions::Condition;
use timing::Duration;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/characters/{character}/effects",
        get(view).post(command),
    )
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Modifier {
    ArmorClass { amount: i32 },
    Initiative { amount: i32 },
    Walk { amount: i32 },
    Speed { amount: i32 },
    SpeedCap { amount: i32 },
    SpeedFactor { amount: i32 },
    Resistance { damage_type: Option<DamageType> },
    Immunity { damage_type: Option<DamageType> },
    Vulnerability { damage_type: Option<DamageType> },
}

impl Modifier {
    fn valid_declaration(self) -> bool {
        match self {
            Self::ArmorClass { amount } | Self::Initiative { amount } => {
                (-20..=20).contains(&amount) && amount != 0
            }
            Self::Walk { amount } => (-300..=300).contains(&amount) && amount != 0,
            Self::Speed { .. } | Self::SpeedCap { .. } | Self::SpeedFactor { .. } => false,
            Self::Resistance { .. } | Self::Immunity { .. } | Self::Vulnerability { .. } => true,
        }
    }

    fn damage_defense(self) -> Option<Defense> {
        let (kind, damage_type) = match self {
            Self::Resistance { damage_type } => (DefenseKind::Resistance, damage_type),
            Self::Immunity { damage_type } => (DefenseKind::Immunity, damage_type),
            Self::Vulnerability { damage_type } => (DefenseKind::Vulnerability, damage_type),
            _ => return None,
        };
        Some(Defense {
            kind,
            damage_type,
            applicability: Applicability::Applies,
        })
    }

    fn stat_adjustment(self, key: &str) -> Option<(ModifierOperation, f64)> {
        use ModifierOperation::{Add, Maximum, Multiply};
        match self {
            Self::ArmorClass { amount } if key == "armor.class" => Some((Add, f64::from(amount))),
            Self::Initiative { amount } if key == "initiative" => Some((Add, f64::from(amount))),
            Self::Walk { amount } if key == "movement.walk" => Some((Add, f64::from(amount))),
            Self::Speed { amount } if key.starts_with("movement.") => {
                Some((Add, f64::from(amount)))
            }
            Self::SpeedCap { amount } if key.starts_with("movement.") => {
                Some((Maximum, f64::from(amount)))
            }
            Self::SpeedFactor { amount } if key.starts_with("movement.") => {
                Some((Multiply, f64::from(amount) / 100.0))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum QualifiedRule {
    Shield,
    Longstrider,
    Haste,
    Slow,
    Stunned2014,
    Condition(Condition),
}

impl QualifiedRule {
    fn for_reference(reference: &EntryRef) -> Option<Self> {
        let revision = reference.legacy_revision()?;
        let edition = match reference.pack_id.as_str() {
            "official.phb-2014" => "phb-2014",
            "official.phb-2024" => "phb-2024",
            _ => return None,
        };
        let (kind, id) = reference.entry_id.split_once('.')?;
        let (namespace, slug) = id.split_once('.')?;
        if namespace != edition {
            return None;
        }
        match (kind, slug, revision) {
            ("spell", "n-1-shield", 3) => Some(Self::Shield),
            ("spell", "n-1-longstrider", 3) => Some(Self::Longstrider),
            ("spell", "n-3-haste", 3) => Some(Self::Haste),
            ("spell", "n-3-slow", 3) => Some(Self::Slow),
            ("condition", "condition-grappled", 3) if edition == "phb-2014" => {
                Some(Self::Condition(Condition::Grappled))
            }
            ("condition", "condition-stunned", 1) if edition == "phb-2014" => {
                Some(Self::Stunned2014)
            }
            ("condition", slug, 1) => {
                let code = slug.strip_prefix("condition-")?;
                if edition == "phb-2014" && code == "grappled" {
                    return None;
                }
                serde_json::from_value::<Condition>(json!(code))
                    .ok()
                    .map(Self::Condition)
            }
            _ => None,
        }
    }

    fn condition(self) -> Option<Condition> {
        match self {
            Self::Condition(condition) => Some(condition),
            Self::Stunned2014 => Some(Condition::Stunned),
            _ => None,
        }
    }

    fn applies_mechanics(self) -> bool {
        !self.modifiers().is_empty()
            || self.condition().is_some_and(|condition| {
                condition.prevents_actions() || condition == Condition::Prone
            })
    }

    fn modifiers(self) -> &'static [Modifier] {
        match self {
            Self::Shield => &[Modifier::ArmorClass { amount: 5 }],
            Self::Longstrider => &[Modifier::Speed { amount: 10 }],
            Self::Haste => &[
                Modifier::ArmorClass { amount: 2 },
                Modifier::SpeedFactor { amount: 200 },
            ],
            Self::Slow => &[
                Modifier::ArmorClass { amount: -2 },
                Modifier::SpeedFactor { amount: 50 },
            ],
            Self::Stunned2014 => &[Modifier::SpeedCap { amount: 0 }],
            Self::Condition(Condition::Petrified) => &[
                Modifier::SpeedCap { amount: 0 },
                Modifier::Resistance { damage_type: None },
            ],
            Self::Condition(condition) if condition.blocks_movement() => {
                &[Modifier::SpeedCap { amount: 0 }]
            }
            Self::Condition(_) => &[],
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Effect {
    id: Uuid,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reference: Option<EntryRef>,
    // Legacy transcription records remain manual until Il Dungeon Master
    // explicitly applies or corrects the entry as an operational effect.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    operational: bool,
    #[serde(default)]
    concentration: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    declared_modifiers: Vec<Modifier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    condition: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration: Option<Duration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    definition: Option<Definition>,
}

impl Effect {
    fn rule(&self) -> Option<QualifiedRule> {
        if !self.operational || self.definition.is_some() {
            return None;
        }
        self.condition.map(QualifiedRule::Condition).or_else(|| {
            self.reference
                .as_ref()
                .and_then(QualifiedRule::for_reference)
        })
    }

    fn visible_reference<'a>(&self, pins: &'a [SheetReference]) -> Option<&'a SheetReference> {
        let r = self.reference.as_ref()?;
        pins.iter().find(|pin| {
            (
                pin.pack_id.as_str(),
                pin.pack_version.as_str(),
                pin.entry_id.as_str(),
                pin.revision,
            ) == (
                r.pack_id.as_str(),
                r.pack_version.as_str(),
                r.entry_id.as_str(),
                r.revision,
            )
        })
    }

    fn title(&self, pin: Option<&SheetReference>) -> String {
        if self.reference.is_some() && pin.is_none() {
            "Effetto riservato".to_owned()
        } else if !self.name.is_empty() {
            self.name.clone()
        } else if let Some(condition) = self.condition {
            condition.label().to_owned()
        } else {
            pin.map_or_else(|| "Effetto".to_owned(), |pin| pin.name.clone())
        }
    }

    fn view(
        &self,
        pins: &[SheetReference],
        active_rules: &mut BTreeSet<StackKey>,
        show_anchor: bool,
    ) -> Value {
        let pin = self.visible_reference(pins);
        let hidden = self.reference.is_some() && pin.is_none();
        let rule = self.rule();
        let key = self.stack_key();
        let qualified = key.is_some();
        let counted = key.is_some_and(|key| active_rules.insert(key));
        let modifiers = self
            .declared_modifiers
            .iter()
            .copied()
            .chain(
                rule.filter(|_| counted)
                    .into_iter()
                    .flat_map(QualifiedRule::modifiers)
                    .copied(),
            )
            .chain(self.displayed_modifiers().filter(|_| counted));
        let mut view = json!({
            "id":self.id,
            "name":self.title(pin),
            "description": if hidden { "" } else { self.description.as_str() },
            "reference":pin.and(self.reference.as_ref()),
            "source":pin.map(|pin| format!("{} · {}",pin.source_name,pin.pack_version)),
            "concentration":self.concentration,
            "declaredModifiers":if hidden {&[][..]} else {&self.declared_modifiers},
            "modifiers":if hidden {vec![]} else {modifiers.collect::<Vec<_>>()},
            "qualified":qualified && !hidden,
            "qualifiedContributionSuppressed":qualified && !counted && !hidden,
            "condition":(!hidden).then_some(rule.and_then(QualifiedRule::condition)).flatten(),
        });
        if let Some(duration) = &self.duration {
            view["duration"] = duration.view(show_anchor);
        }
        view
    }

    // Public references can later become restricted. The game log records the
    // movement without catalog labels. Versioned details stay in sheet history.
    fn event_snapshot(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.reference.is_none().then_some(&self.name),
            "concentration": self.concentration,
            "modifiers": if self.reference.is_none() {
                self.declared_modifiers.iter().copied()
                    .chain(self.rule().into_iter().flat_map(QualifiedRule::modifiers).copied()).collect::<Vec<_>>()
            } else { Vec::new() },
            "duration":self.duration.as_ref().map(|duration| duration.view(false)),
        })
    }
}

fn decode_effects(effects: Option<&Value>) -> Result<Vec<Effect>> {
    match effects {
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| Problem::internal()),
        None => Ok(Vec::new()),
    }
}

pub(in crate::platform) fn redact_turn_anchor(effect: &mut Value) {
    if let Some(obj) = effect.as_object_mut() {
        obj.remove("definition");
    }
    if let Some(duration) = effect.get_mut("duration").and_then(Value::as_object_mut) {
        for field in ["anchorParticipantId", "anchorCharacterId", "encounterId"] {
            duration.remove(field);
        }
    }
}

pub(in crate::platform) fn redact_turn_anchors(state: &mut Value) {
    if let Some(effects) = state.get_mut("effects").and_then(Value::as_array_mut) {
        for effect in effects {
            redact_turn_anchor(effect);
        }
    }
}

pub(in crate::platform) fn damage_defenses(effects: Option<&Value>) -> Result<Vec<Defense>> {
    Ok(decode_effects(effects)?
        .iter()
        .flat_map(|effect| {
            effect.declared_modifiers.iter().copied().chain(
                effect
                    .rule()
                    .into_iter()
                    .flat_map(QualifiedRule::modifiers)
                    .copied(),
            )
        })
        .filter_map(Modifier::damage_defense)
        .collect())
}

pub(in crate::platform) fn apply_statistics(
    statistics: &mut RuntimeStatistics,
    state: &Value,
    pins: &[SheetReference],
) -> Result<()> {
    let effects = decode_effects(state.get("effects"))?;
    if effects.is_empty() {
        return Ok(());
    }

    let evaluated = declarative::evaluate(&effects, statistics)?;
    for (key, value) in &mut statistics.values {
        let mut caps = Vec::new();
        let mut factors = Vec::new();
        for (effect, (rule, rows)) in effects.iter().zip(&evaluated) {
            let pin = effect.visible_reference(pins);
            let adjustments = effect
                .declared_modifiers
                .iter()
                .copied()
                .chain(
                    rule.iter()
                        .copied()
                        .flat_map(QualifiedRule::modifiers)
                        .copied(),
                )
                .filter_map(|m| m.stat_adjustment(key))
                .chain(rows.iter().filter_map(|r| r.adjustment(key)));
            for (operation, amount) in adjustments {
                let change = Contribution {
                    source: pin.and(effect.reference.as_ref()).cloned(),
                    level: None,
                    operation,
                    amount,
                    description: effect.title(pin),
                    applied: true,
                };
                if operation == ModifierOperation::Maximum {
                    // Speed caps apply after speed bonuses regardless of application order.
                    caps.push((change, pin.is_none() && effect.reference.is_some()));
                } else if operation == ModifierOperation::Multiply {
                    factors.push((change, pin.is_none() && effect.reference.is_some()));
                } else {
                    value.apply_runtime_contribution(change);
                    if pin.is_none() && effect.reference.is_some() {
                        value.contributions.pop();
                    }
                }
            }
        }
        for (change, hidden) in factors.into_iter().chain(caps) {
            value.apply_runtime_contribution(change);
            if hidden {
                value.contributions.pop();
            }
        }
        if key.starts_with("movement.") && value.value < 0.0 && value.override_value.is_none() {
            value.apply_runtime_contribution(Contribution {
                source: None,
                level: None,
                operation: ModifierOperation::Minimum,
                amount: 0.0,
                description: "Velocità minima".into(),
                applied: true,
            });
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Sheet {
    revision: i32,
    account_id: Uuid,
    state: Value,
    playable: bool,
}

async fn load(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
    write: bool,
) -> Result<Sheet> {
    require_module_tx(tx, campaign, "character-builder").await?;
    let sql = "SELECT s.revision, s.account_id, s.state,
            c.status='active' AND COALESCE(l.death_state='alive',true) AS playable
         FROM grimoria.character_sheets s
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(s.campaign_id,s.character_id)
         LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id
         WHERE s.campaign_id=$1 AND c.id=$2 AND ($3 OR s.account_id=$4)";
    let lock = if write {
        " FOR UPDATE OF c,s"
    } else {
        " FOR SHARE OF c,s"
    };
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{sql}{lock}")))
        .bind(campaign)
        .bind(character)
        .bind(actor.is_dm)
        .bind(actor.account_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(Problem::missing)
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    let sheet = load(&mut tx, &actor, campaign, character, false).await?;
    let effects = decode_effects(sheet.state.get("effects"))?;
    let references = if effects.iter().any(|effect| effect.reference.is_some()) {
        sheet_references(&mut tx, campaign, actor.account_id, actor.is_dm, character).await?
    } else {
        Vec::new()
    };
    let session_id = live_session(&mut tx, campaign).await?;
    let mut active_rules = BTreeSet::new();
    let response = json!({
        "revision":sheet.revision,
        "membershipEpoch":actor.membership_epoch,
        "sessionId":session_id,
        "canManage":actor.is_dm && sheet.playable,
        "effects":effects.iter().map(|effect| effect.view(&references, &mut active_rules, false)).collect::<Vec<_>>(),
    });
    tx.commit().await?;
    Ok(Json(response))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EffectInput {
    name: String,
    description: String,
    reference: Option<EntryRef>,
    concentration: bool,
    modifiers: Vec<Modifier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    condition: Option<Condition>,
}

impl EffectInput {
    fn effect(self, id: Uuid) -> Result<Effect> {
        let name = self.name.trim().to_owned();
        let description = self.description.trim().to_owned();
        let duplicate = self.modifiers.iter().enumerate().any(|(index, modifier)| {
            self.modifiers[..index].iter().any(|other| {
                other == modifier
                    || (std::mem::discriminant(other) == std::mem::discriminant(modifier)
                        && modifier.damage_defense().is_none())
            })
        });
        if (name.is_empty() && self.reference.is_none() && self.condition.is_none())
            || name.chars().count() > 160
            || description.chars().count() > 8_000
            || duplicate
            || self
                .modifiers
                .iter()
                .any(|modifier| !modifier.valid_declaration())
        {
            return Err(Problem::bad(
                "Nome, descrizione o modificatori dell’effetto non validi.",
            ));
        }
        Ok(Effect {
            id,
            name,
            description,
            reference: self.reference,
            operational: true,
            concentration: self.concentration,
            declared_modifiers: self.modifiers,
            condition: self.condition,
            duration: None,
            definition: None,
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Apply {
        effect: EffectInput,
    },
    Correct {
        effect_id: Uuid,
        effect: EffectInput,
    },
    End {
        effect_id: Uuid,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    operation: Operation,
}

async fn bind_source(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    owner: Uuid,
    character: Uuid,
    before: Option<&Effect>,
    after: &Effect,
) -> Result<()> {
    let Some(reference) = after.reference.as_ref() else {
        return Ok(());
    };
    let existing = before.is_some_and(|effect| effect.reference.as_ref() == Some(reference));
    if existing {
        return Ok(());
    }
    let release: Uuid = sqlx::query_scalar(
        "SELECT e.release_id FROM grimoria.campaign_catalog_entries e
         WHERE e.campaign_id=$1
           AND (e.pack_id,e.version,e.entry_id,e.revision)=($2,$3,$4,$5)
           AND e.kind IN ('spell','condition','feat','feature','trait','effect')
           AND NOT EXISTS (
               SELECT FROM grimoria.catalog_references p JOIN grimoria.catalog_releases r
                 ON r.id=p.release_id
               WHERE p.campaign_id=$1 AND p.character_id=$6
                 AND (r.pack_id,r.version,p.entry_id,p.revision)=($2,$3,$4,$5)
                 AND p.release_id<>e.release_id
           )",
    )
    .bind(campaign)
    .bind(&reference.pack_id)
    .bind(&reference.pack_version)
    .bind(&reference.entry_id)
    .bind(reference.revision)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Problem::bad("Fonte dell’effetto non disponibile."))?;
    pin_reference(tx, campaign, owner, character, release, reference).await
}

async fn command(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Command>, JsonRejection>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let Json(input) = input.map_err(|_| Problem::bad("Comando effetti non valido."))?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let sheet = load(&mut tx, &actor, campaign, character, true).await?;
    if !sheet.playable {
        return Err(Problem::forbidden());
    }
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(outcome) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "character.effects",
        &(character, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(outcome));
    }
    let session_id = require_session(&mut tx, campaign, input.expected_session_id).await?;
    if input.expected_revision != sheet.revision {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "revision_conflict",
            "La scheda è cambiata. Aggiorna gli effetti e riprova.",
        ));
    }
    let mut effects = decode_effects(sheet.state.get("effects"))?;
    let (kind, previous, next) = match input.operation {
        Operation::Apply { effect } => {
            let mut effect = effect.effect(Uuid::new_v4())?;
            declarative::hydrate(&mut tx, campaign, Some(character), None, &mut effect).await?;
            effects.push(effect.clone());
            ("character.effect_applied", None, Some(effect))
        }
        Operation::Correct { effect_id, effect } => {
            let current = effects
                .iter_mut()
                .find(|row| row.id == effect_id)
                .ok_or_else(Problem::missing)?;
            let mut effect = effect.effect(effect_id)?;
            effect.duration = current.duration.clone();
            effect.condition = effect.condition.or(current.condition);
            declarative::hydrate(
                &mut tx,
                campaign,
                Some(character),
                Some(current),
                &mut effect,
            )
            .await?;
            let previous = std::mem::replace(current, effect.clone());
            ("character.effect_corrected", Some(previous), Some(effect))
        }
        Operation::End { effect_id } => {
            let index = effects
                .iter()
                .position(|row| row.id == effect_id)
                .ok_or_else(Problem::missing)?;
            ("character.effect_ended", Some(effects.remove(index)), None)
        }
    };
    if let Some(next) = &next {
        bind_source(
            &mut tx,
            campaign,
            sheet.account_id,
            character,
            previous.as_ref(),
            next,
        )
        .await?;
    }
    let ended = declarative::end_incompatible(&mut effects);
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets
         SET state=jsonb_set(state,'{effects}',$3), revision=revision+1, updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
    )
    .bind(campaign).bind(character).bind(DbJson(&effects)).fetch_one(&mut *tx).await?;
    let event_id = record_event(
        &mut tx,
        campaign,
        &actor,
        GameEvent {
            kind,
            session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: json!(previous.as_ref().map(Effect::event_snapshot)),
            after: json!(next.as_ref().map(Effect::event_snapshot)),
            disclosure: None,
        },
    )
    .await?;
    append_history(
        &mut tx,
        campaign,
        character,
        revision,
        actor.account_id,
        kind,
        json!({"before": previous, "after": next, "endedEffectIds": ended.iter().map(|e|e.id).collect::<Vec<_>>(), "gameEventId": event_id}),
    )
    .await?;
    let outcome = json!({"commandId":meta.command_id,"revision":revision,"eventId":event_id});
    complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
    changed_for_character(
        &mut tx,
        campaign,
        sheet.account_id,
        "character.sheet_changed",
    )
    .await?;
    tx.commit().await?;
    Ok(Json(outcome))
}
