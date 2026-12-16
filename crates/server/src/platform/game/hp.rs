//! Authoritative hit point commands for existing character sheets.

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use grimoria_compendium::hit_points::{
    Action, Applicability, AttackSource, DamageBasis, DamagePart, DamageType, Defense, DefenseKind,
    Error, HitPoints, Mode, Resolution, TemporaryChoice,
    life::{self, Life},
    resolve,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool, Postgres, Transaction, types::Json as DbJson};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, begin_mechanics, changed_for_character, complete,
    effects::{self, CheckScope, NextPhysicalDice},
    policy::{self, CharacterAccess, HitPointAction},
    record_event, require_enrollment, reserve,
};
use crate::platform::{Problem, Result, options::require_module_tx};

mod reaction;
mod resurrection;

use super::transformation::{self, Active, HealthChange};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/hp",
            get(view).post(command),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/hp/preview",
            post(preview),
        )
        .merge(reaction::routes())
        .merge(resurrection::routes())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Capabilities {
    edit_current: bool,
    apply_healing: bool,
    apply_damage: bool,
    edit_maximum: bool,
    edit_temporary: bool,
    grant_temporary: bool,
    configure_rules: bool,
    override_damage: bool,
    record_death_save: bool,
    correct_death_saves: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    revision: i32,
    membership_epoch: Uuid,
    session_id: Option<Uuid>,
    hit_points: HitPoints,
    life: Life,
    mode: Mode,
    capabilities: Capabilities,
    #[serde(skip_serializing_if = "Option::is_none")]
    death_save_physical_dice: Option<NextPhysicalDice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    defenses: Option<Vec<DefenseInput>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ranged_weapon_shields: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resurrection: Option<resurrection::Capacity>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewInput {
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    operation: Operation,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandInput {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    cast_result: Option<super::CastResultLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    creature_action_result_id: Option<Uuid>,
    operation: Operation,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    revision: i32,
    requires_confirmation: bool,
    resolution: Option<Resolution>,
    life: Life,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandOutput {
    command_id: Uuid,
    event_id: Uuid,
    revision: i32,
    resolution: Option<Resolution>,
    life: Life,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::platform) enum Operation {
    SetCurrent {
        current: u32,
    },
    SetMaximum {
        maximum: u32,
    },
    SetTemporary {
        temporary: u32,
    },
    Heal {
        amount: u32,
    },
    Damage {
        basis: DamageBasis,
        parts: Vec<PartInput>,
        #[serde(skip_serializing_if = "Option::is_none")]
        provenance: Option<DamageProvenance>,
        #[serde(default)]
        confirm_assisted: bool,
        override_final: Option<Vec<u32>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        critical: bool,
    },
    GrantTemporary {
        amount: u32,
        #[serde(default)]
        replace: bool,
    },
    DeathSave {
        natural: u8,
        total: i32,
        #[serde(skip_serializing_if = "Option::is_none")]
        expected_physical_dice: Option<String>,
    },
    CorrectDeathSaves {
        successes: u8,
        failures: u8,
        stable: bool,
    },
    ConfigureRules {
        mode: Mode,
        defenses: Vec<DefenseInput>,
    },
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct DamageProvenance {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) attack_source: Option<AttackSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    magical: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    silvered: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    adamantine: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_light: Option<TargetLight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) held_shield: Option<ShieldAttestation>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum TargetLight {
    Bright,
    Dim,
    Darkness,
}

impl DamageProvenance {
    pub(in crate::platform) fn applies_to(&self, qualifier: &str) -> Option<bool> {
        let nonmagical = match self.attack_source {
            Some(AttackSource::SpellAttack) => Some(false),
            _ => self.magical.map(|magical| !magical),
        };
        let attack = self
            .attack_source
            .map(|source| source != AttackSource::NotAttack);
        let nonmagical_attack = both(nonmagical, attack);
        let dim_or_dark = self
            .target_light
            .map(|light| matches!(light, TargetLight::Dim | TargetLight::Darkness));
        match qualifier {
            "nonmagical" => nonmagical,
            "nonmagicalAttack" => nonmagical_attack,
            "nonmagicalAttackWithoutSilver" => {
                both(nonmagical_attack, self.silvered.map(|value| !value))
            }
            "nonmagicalAttackWithoutAdamantine" => {
                both(nonmagical_attack, self.adamantine.map(|value| !value))
            }
            "targetInDimLightOrDarkness" => dim_or_dark,
            "nonmagicalAttackInDimLightOrDarkness" => both(nonmagical_attack, dim_or_dark),
            _ => None,
        }
    }
}

fn both(first: Option<bool>, second: Option<bool>) -> Option<bool> {
    match (first, second) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ShieldAttestation {
    pub(super) item_id: Uuid,
    pub(super) item_revision: i32,
    pub(super) held: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform) struct PartInput {
    #[serde(rename = "type")]
    damage_type: PartType,
    amount: u32,
}

impl PartInput {
    pub(in crate::platform) fn set_rolled_damage(&mut self, signed_amount: i64) -> Result<()> {
        self.amount = u32::try_from(signed_amount.max(0))
            .map_err(|_| Problem::bad("Il totale del dado attestato non è valido."))?;
        Ok(())
    }

    pub(in crate::platform) fn damage_part(&self) -> DamagePart {
        DamagePart {
            amount: self.amount,
            damage_type: self.damage_type.typed(),
        }
    }

    pub(in crate::platform) fn typed_amount(&self) -> Option<(DamageType, u32)> {
        Some((self.damage_type.typed()?, self.amount))
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(untagged)]
enum PartType {
    Typed(DamageType),
    Generic(GenericType),
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum GenericType {
    Generic,
}

impl PartType {
    fn typed(self) -> Option<DamageType> {
        match self {
            Self::Typed(kind) => Some(kind),
            Self::Generic(_) => None,
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform) struct Rules {
    pub(in crate::platform) mode: Mode,
    pub(in crate::platform) defenses: Vec<DefenseInput>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform) struct DefenseInput {
    #[serde(rename = "type")]
    damage_type: DefenseType,
    kind: DefenseKind,
    applicability: DefenseApplicability,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
enum DefenseType {
    Typed(DamageType),
    All(AllDamage),
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum AllDamage {
    All,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum DefenseApplicability {
    Always,
    Table,
}

impl DefenseInput {
    pub(in crate::platform) fn typed(
        kind: DefenseKind,
        damage_type: DamageType,
        conditional: bool,
    ) -> Self {
        Self {
            kind,
            damage_type: DefenseType::Typed(damage_type),
            applicability: if conditional {
                DefenseApplicability::Table
            } else {
                DefenseApplicability::Always
            },
        }
    }
}

impl From<DefenseInput> for Defense {
    fn from(value: DefenseInput) -> Self {
        let damage_type = match value.damage_type {
            DefenseType::Typed(kind) => Some(kind),
            DefenseType::All(_) => None,
        };
        let applicability = match value.applicability {
            DefenseApplicability::Always => Applicability::Applies,
            DefenseApplicability::Table => Applicability::Unknown,
        };
        Self {
            damage_type,
            kind: value.kind,
            applicability,
        }
    }
}

struct HpContext<'a> {
    tx: Transaction<'a, Postgres>,
    actor: GameActor,
    campaign: Uuid,
    character: CharacterAccess,
    revision: i32,
    hit_points: HitPoints,
    base_maximum: u32,
    state: Value,
    transformation: Option<Active>,
    life: Life,
    object_body_life: Option<Life>,
    rules: Rules,
}

impl<'a> HpContext<'a> {
    async fn open(
        pool: &'a PgPool,
        headers: &HeaderMap,
        campaign: Uuid,
        character: Uuid,
        write: bool,
    ) -> Result<Self> {
        let (mut tx, actor) = begin_mechanics(pool, headers, campaign).await?;
        require_module_tx(&mut tx, campaign, "character-builder").await?;
        if write {
            super::concentration::lock(&mut tx, campaign).await?;
        }
        Self::with_actor(tx, actor, campaign, character, write).await
    }

    async fn with_actor(
        mut tx: Transaction<'a, Postgres>,
        actor: GameActor,
        campaign: Uuid,
        character: Uuid,
        write: bool,
    ) -> Result<Self> {
        let lock = if write {
            "FOR UPDATE OF c, s"
        } else {
            "FOR SHARE OF c, s"
        };
        let (account_id, active, revision, DbJson(hit_points), state): (
            Uuid, bool, i32, DbJson<HitPoints>, Value,
        ) = sqlx::query_as(AssertSqlSafe(format!(
                "SELECT c.account_id, c.status = 'active', s.revision, s.state -> 'hitPoints',
                        s.state
                 FROM grimoria.characters c
                 JOIN grimoria.character_sheets s ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
                 WHERE c.campaign_id = $1 AND c.id = $2 AND ($3 OR c.account_id = $4)
                 {lock}"
            )))
            .bind(campaign)
            .bind(character)
            .bind(actor.is_dm)
            .bind(actor.account_id)
            .fetch_one(&mut *tx)
            .await?;

        // Read after acquiring the character and sheet locks. A lifecycle or
        // rule change might have committed while this transaction waited.
        let (status, stable, successes, failures, rules): (
            String,
            bool,
            i16,
            i16,
            Option<DbJson<Rules>>,
        ) = sqlx::query_as(
            "SELECT COALESCE(l.death_state, 'alive'), COALESCE(l.stable, false),
                        COALESCE(l.death_save_successes, 0::smallint), COALESCE(l.death_save_failures, 0::smallint),
                        r.configuration
                 FROM (SELECT $1::uuid AS character_id) AS target
                 LEFT JOIN grimoria.character_sheet_lifecycle l USING (character_id)
                 LEFT JOIN grimoria.character_hp_rules r ON r.character_id = target.character_id
                     AND r.campaign_id = $2",
        )
        .bind(character)
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
        let base_maximum = hit_points.maximum;
        let hit_points = super::effects::exhaustion::hit_points(&state)?;
        let transformation = Active::read(state.get("transformation"))?;
        let read_life =
            |points| Life::from_status(points, &status, stable, successes as u8, failures as u8);
        let life = read_life(hit_points);
        let object_body_life = transformation
            .as_ref()
            .and_then(Active::object_original_points)
            .map(read_life);
        Ok(Self {
            tx,
            actor,
            campaign,
            character: CharacterAccess {
                id: character,
                account_id,
                active,
                alive: !matches!(life.state, life::State::Pending | life::State::Finalized),
            },
            revision,
            hit_points,
            base_maximum,
            transformation,
            state,
            life,
            object_body_life,
            rules: rules.map(|DbJson(rules)| rules).unwrap_or_default(),
        })
    }

    async fn authorize(
        &mut self,
        operation: &Operation,
        session: Option<Uuid>,
        replay_possible: bool,
    ) -> Result<Option<Uuid>> {
        if operation.requires_dm() && !self.actor.is_dm {
            return Err(Problem::forbidden());
        }
        let target = CharacterAccess {
            alive: self.character.alive
                || (replay_possible && self.life.state == life::State::Pending),
            ..self.character
        };
        policy::authorize(
            &mut self.tx,
            self.campaign,
            &self.actor,
            &target,
            operation.policy_action(),
            session,
        )
        .await
    }

    fn require_revision(&self, expected: i32) -> Result<()> {
        if self.revision != expected {
            return Err(conflict(
                "revision_conflict",
                "I PF o le regole della scheda sono cambiati. Aggiorna i dati e riprova.",
            ));
        }
        Ok(())
    }

    async fn resolve(
        &mut self,
        operation: &Operation,
    ) -> Result<(Option<Resolution>, Life, HealthChange)> {
        if !self.character.alive {
            return Err(Problem::forbidden());
        }
        if transformation::object::is_effective(&self.state) {
            if !matches!(operation, Operation::Damage { .. }) {
                return Err(Problem::conflict(
                    "Registra il danno al profilo dell’oggetto.",
                ));
            }
            let rules = transformation::object::damage_rules(self.rules.mode);
            let mut resolution = operation.resolve(self.hit_points, &rules, &[], false)?;
            let form = if let Some(result) = resolution.as_mut() {
                transformation::after_health(
                    self.transformation.as_ref(),
                    self.state.get("effects"),
                    result,
                    false,
                    self.life,
                    false,
                )?
            } else {
                HealthChange::default()
            };
            let life = if form.ended {
                self.object_body_life.unwrap_or(self.life)
            } else {
                self.life
            };
            return Ok((resolution, life, form));
        }
        let mut resolution = match operation {
            Operation::DeathSave { natural, total, .. } => {
                let (life, recovers) = self.life.record(*natural, *total).map_err(life_problem)?;
                let blocked =
                    recovers && super::effects::prevents_healing(self.state.get("effects"))?;
                let resolution = if recovers {
                    Operation::Heal { amount: 1 }.resolve(
                        self.hit_points,
                        &self.rules,
                        &[],
                        blocked,
                    )?
                } else {
                    None
                };
                return Ok((
                    resolution,
                    if blocked { self.life } else { life },
                    HealthChange::default(),
                ));
            }
            Operation::CorrectDeathSaves {
                successes,
                failures,
                stable,
            } => {
                let life = self
                    .life
                    .correct(*successes, *failures, *stable)
                    .map_err(life_problem)?;
                return Ok((None, life, HealthChange::default()));
            }
            Operation::SetMaximum { maximum } if *maximum > 0 => {
                let effective =
                    super::effects::exhaustion::maximum(*maximum, self.state.get("effects"))?;
                Operation::SetMaximum { maximum: effective }.resolve(
                    self.hit_points,
                    &self.rules,
                    &[],
                    false,
                )?
            }
            _ => {
                let defenses = if matches!(
                    operation,
                    Operation::Damage {
                        basis: DamageBasis::Original,
                        override_final: None,
                        ..
                    }
                ) && self.rules.mode != Mode::Manual
                {
                    let Operation::Damage { provenance, .. } = operation else {
                        unreachable!()
                    };
                    let mut qualified = if let Some(form) = self
                        .transformation
                        .as_ref()
                        .filter(|form| !form.suspended())
                    {
                        form.damage_defenses(
                            &mut self.tx,
                            self.campaign,
                            self.character.id,
                            provenance.as_ref(),
                        )
                        .await?
                    } else {
                        let (species, grants): (Option<Value>, Option<Value>) = sqlx::query_as(
                            "SELECT build->'species', evaluation->'grants'
                             FROM grimoria.character_sheets WHERE campaign_id = $1 AND character_id = $2",
                        )
                        .bind(self.campaign)
                        .bind(self.character.id)
                        .fetch_one(&mut *self.tx)
                        .await?;
                        crate::platform::builder::runtime_statistics::damage_defenses(
                            species, grants,
                        )
                    };
                    qualified.extend(super::effects::damage_defenses_for_sheet(&self.state)?);
                    qualified.extend(
                        super::equipment::damage_defense::defenses(
                            &mut self.tx,
                            self.campaign,
                            &self.actor,
                            self.character.id,
                            &self.state,
                            provenance.as_ref(),
                        )
                        .await?,
                    );
                    qualified
                } else {
                    Vec::new()
                };
                let blocked = matches!(operation, Operation::Heal { .. })
                    && super::effects::prevents_healing(self.state.get("effects"))?;
                operation.resolve(self.hit_points, &self.rules, &defenses, blocked)?
            }
        };
        let form = if let Some(result) = &mut resolution {
            transformation::after_health(
                self.transformation.as_ref(),
                self.state.get("effects"),
                result,
                operation.replaces_temporary(),
                self.life,
                operation.critical(),
            )?
        } else {
            HealthChange::default()
        };
        let life = form
            .life_resolution
            .as_ref()
            .or(resolution.as_ref())
            .map_or(self.life, |result| {
                self.life.after_hit_points(result, operation.critical())
            });
        Ok((resolution, life, form))
    }

    fn death_save_physical_dice(&self) -> Result<Option<NextPhysicalDice>> {
        effects::next_physical_dice(
            self.state.get("effects"),
            CheckScope::Save,
            self.character.id,
        )
    }

    async fn save(
        &mut self,
        operation: &Operation,
        resolution: Option<&Resolution>,
        life: Life,
        form: &HealthChange,
        physical_dice_consumed: bool,
    ) -> Result<(i32, usize, usize, bool, bool)> {
        let previous_stable = self.life.state == life::State::Stable;
        let stable = life.state == life::State::Stable;
        let pending = life.state == life::State::Pending;
        let object_active = transformation::object::is_effective(&self.state);
        if !object_active
            && (pending
                || stable != previous_stable
                || life.successes != self.life.successes
                || life.failures != self.life.failures)
        {
            sqlx::query(
                "INSERT INTO grimoria.character_sheet_lifecycle
                     (character_id, death_state, stable, death_save_successes, death_save_failures)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (character_id) DO UPDATE SET death_state = EXCLUDED.death_state,
                     stable = EXCLUDED.stable, death_save_successes = EXCLUDED.death_save_successes,
                     death_save_failures = EXCLUDED.death_save_failures",
            )
            .bind(self.character.id)
            .bind(if pending { "pending" } else { "alive" })
            .bind(stable)
            .bind(i16::from(life.successes))
            .bind(i16::from(life.failures))
            .execute(&mut *self.tx)
            .await?;
        }
        if let Operation::ConfigureRules { mode, defenses } = operation {
            sqlx::query(
                "INSERT INTO grimoria.character_hp_rules (campaign_id, character_id, configuration)
                 VALUES ($1, $2, $3)
                 ON CONFLICT (character_id) DO UPDATE SET configuration = EXCLUDED.configuration",
            )
            .bind(self.campaign)
            .bind(self.character.id)
            .bind(DbJson(Rules {
                mode: *mode,
                defenses: defenses.clone(),
            }))
            .execute(&mut *self.tx)
            .await?;
            super::concentration::restrict_pending(
                &mut self.tx,
                self.campaign,
                self.character.id,
                *mode,
            )
            .await?;
        }
        let incapacitated = !object_active
            && self.life.state == life::State::Healthy
            && matches!(life.state, life::State::Dying | life::State::Pending);
        let damaged = !object_active && resolution.is_some_and(|value| value.total_damage > 0);
        let (mut effects, ended, damage_ended, consequence_incapacitated) = if let Some(rows) =
            self.state.get("effects")
            && (incapacitated || damaged || form.ended)
        {
            let mut state = json!({"effects":rows});
            if form.ended
                && let Some(active) = &self.transformation
            {
                transformation::remove_form_effect(&mut state["effects"], active)?;
            }
            let (damage_ended, consequence_incapacitated) = if damaged {
                super::effects::end_on_damage(
                    &mut self.tx,
                    self.campaign,
                    self.character.id,
                    &mut state,
                )
                .await?
            } else {
                (0, false)
            };
            let ended = if incapacitated || consequence_incapacitated {
                super::runtime::activation::end_on_incapacitation(&mut state)?
            } else {
                0
            };
            (
                (ended > 0 || damage_ended > 0 || form.ended).then(|| state["effects"].clone()),
                ended,
                damage_ended,
                consequence_incapacitated,
            )
        } else {
            (None, 0, 0, false)
        };
        if effects.is_none() && physical_dice_consumed {
            effects = self.state.get("effects").cloned();
        }
        let mut stored_points = resolution.map(|value| HitPoints {
            maximum: form.stored_maximum.unwrap_or(match operation {
                Operation::SetMaximum { maximum } => *maximum,
                _ => self.base_maximum,
            }),
            ..value.after
        });
        let mut form_ended = form.ended;
        if pending
            && !form_ended
            && self
                .transformation
                .as_ref()
                .is_some_and(Active::ends_on_death)
        {
            let mut state = self.state.clone();
            if let Some(points) = stored_points {
                state["hitPoints"] = json!(points);
            }
            if let Some(rows) = effects {
                state["effects"] = rows;
            }
            form_ended = transformation::end_on_death(&mut state)?;
            effects = Some(std::mem::take(&mut state["effects"]));
            stored_points = Some(
                serde_json::from_value(std::mem::take(&mut state["hitPoints"]))
                    .map_err(|_| Problem::internal())?,
            );
        }
        let revision = sqlx::query_scalar(
            "UPDATE grimoria.character_sheets
             SET state = (CASE WHEN $5 THEN state - 'transformation' ELSE state END)
                 || CASE WHEN $3::jsonb IS NULL THEN '{}'::jsonb
                    ELSE jsonb_build_object('hitPoints', (state -> 'hitPoints') || $3) END
                 || CASE WHEN $4::jsonb IS NULL THEN '{}'::jsonb
                    ELSE jsonb_build_object('effects', $4) END
                 || CASE WHEN $6::jsonb IS NULL THEN '{}'::jsonb
                    ELSE jsonb_build_object('transformation', $6) END,
                 revision = revision + 1, updated_at = clock_timestamp()
             WHERE campaign_id = $1 AND character_id = $2
             RETURNING revision",
        )
        .bind(self.campaign)
        .bind(self.character.id)
        .bind(stored_points.map(DbJson))
        .bind(effects)
        .bind(form_ended)
        .bind(form.active.as_ref().filter(|_| !form_ended))
        .fetch_one(&mut *self.tx)
        .await?;
        Ok((
            revision,
            ended,
            damage_ended,
            consequence_incapacitated,
            form_ended,
        ))
    }
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<View>> {
    let mut context = HpContext::open(&pool, &headers, campaign, character, false).await?;
    let effective = policy::effective(
        &mut context.tx,
        campaign,
        &context.actor,
        &context.character,
    )
    .await?;
    let permission = effective.hit_points;
    let manage_hp = permission.set_current && context.actor.is_dm;
    let resurrection = resurrection::capacity(&context)?;
    let ranged_weapon_shields = if manage_hp {
        super::equipment::damage_defense::shields(
            &mut context.tx,
            campaign,
            &context.actor,
            character,
            &context.state,
        )
        .await?
    } else {
        Vec::new()
    };
    let object_body = transformation::object::is_effective(&context.state);
    let record_death_save =
        !object_body && permission.death_save && context.life.state == life::State::Dying;
    let death_save_physical_dice = if record_death_save {
        context.death_save_physical_dice()?
    } else {
        None
    };
    let view = View {
        revision: context.revision,
        membership_epoch: context.actor.membership_epoch,
        session_id: effective.session_id,
        hit_points: context.hit_points,
        life: context.life,
        mode: context.rules.mode,
        death_save_physical_dice,
        capabilities: Capabilities {
            edit_current: !object_body && permission.set_current,
            apply_healing: !object_body && permission.heal,
            apply_damage: permission.damage,
            edit_maximum: !object_body && manage_hp,
            edit_temporary: !object_body && manage_hp,
            grant_temporary: !object_body && manage_hp,
            configure_rules: !object_body && manage_hp,
            override_damage: manage_hp,
            record_death_save,
            correct_death_saves: !object_body
                && manage_hp
                && matches!(context.life.state, life::State::Dying | life::State::Stable),
        },
        defenses: context.actor.is_dm.then(|| {
            if object_body {
                transformation::object::damage_rules(context.rules.mode).defenses
            } else {
                context.rules.defenses
            }
        }),
        ranged_weapon_shields,
        resurrection,
    };
    context.tx.commit().await?;
    Ok(Json(view))
}

async fn preview(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<PreviewInput>, JsonRejection>,
) -> Result<Json<Preview>> {
    let Json(input) = input.map_err(|_| Problem::bad("Controlla i dati dell'anteprima PF."))?;
    let mut context = HpContext::open(&pool, &headers, campaign, character, false).await?;
    context
        .authorize(&input.operation, input.expected_session_id, false)
        .await?;
    require_enrollment(&context.actor, input.expected_membership_epoch)?;
    context.require_revision(input.expected_revision)?;
    let (resolution, life, _) = context.resolve(&input.operation).await?;
    if let Operation::DeathSave {
        expected_physical_dice,
        ..
    } = &input.operation
    {
        effects::verify_physical_dice(
            context.death_save_physical_dice()?.as_ref(),
            expected_physical_dice.as_deref(),
        )?;
    }
    let result = Preview {
        revision: context.revision,
        requires_confirmation: input.operation.needs_confirmation(context.rules.mode),
        resolution,
        life,
    };
    context.tx.commit().await?;
    Ok(Json(result))
}

async fn command(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<CommandInput>, JsonRejection>,
) -> Result<Json<Value>> {
    let Json(mut input) = input.map_err(|_| Problem::bad("Controlla i dati del comando PF."))?;
    super::super::runtime_timing::command("received", input.command_id, None);
    let mut context = HpContext::open(&pool, &headers, campaign, character, true).await?;
    let session_id = context
        .authorize(&input.operation, input.expected_session_id, true)
        .await?;
    require_enrollment(&context.actor, input.expected_membership_epoch)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let kind = input.operation.kind();
    if let Some(result) = reserve(
        &mut context.tx,
        campaign,
        &context.actor,
        &meta,
        kind,
        &(character, &input),
    )
    .await?
    {
        context.tx.commit().await?;
        return Ok(Json(result));
    }
    context.require_revision(input.expected_revision)?;
    if (input.cast_result.is_some() || input.creature_action_result_id.is_some())
        && !context.actor.is_dm
    {
        return Err(Problem::forbidden());
    }
    if let Some(result_id) = input.creature_action_result_id {
        if input.cast_result.is_some() {
            return Err(Problem::bad("Collega una sola fonte del danno."));
        }
        crate::platform::combat::register_creature_action_damage(
            &mut context.tx,
            campaign,
            session_id,
            &context.actor,
            result_id,
            crate::platform::combat::CreatureActionRecipient::Character(character),
            &mut input.operation,
            meta.command_id,
        )
        .await?;
    }
    let result = apply(
        &mut context,
        &input.operation,
        session_id,
        meta.command_id,
        None,
    )
    .await?;
    if let Some(link) = &input.cast_result {
        link.register(
            &mut context.tx,
            campaign,
            session_id,
            &context.actor,
            super::HealthRecipient::Character {
                id: character,
                previous_revision: input.expected_revision,
            },
            input.operation.cast_decision(
                &result["resolution"]["before"],
                &result["resolution"]["after"],
                &result["resolution"]["totalDamage"],
            )?,
            meta.command_id,
        )
        .await?;
    }
    complete(&mut context.tx, campaign, &context.actor, &meta, &result).await?;
    super::super::runtime_timing::command(
        "outbox_started",
        meta.command_id,
        result["revision"].as_i64().map(|value| value as i32),
    );
    changed_for_character(
        &mut context.tx,
        campaign,
        context.character.account_id,
        "character.sheet_changed",
    )
    .await?;
    super::super::runtime_timing::command(
        "commit_started",
        meta.command_id,
        result["revision"].as_i64().map(|value| value as i32),
    );
    context.tx.commit().await?;
    super::super::runtime_timing::command(
        "committed",
        meta.command_id,
        result["revision"].as_i64().map(|value| value as i32),
    );
    Ok(Json(result))
}

async fn apply(
    context: &mut HpContext<'_>,
    operation: &Operation,
    session_id: Option<Uuid>,
    command_id: Uuid,
    reaction: Option<Value>,
) -> Result<Value> {
    let campaign = context.campaign;
    let character = context.character.id;
    let kind = operation.kind();
    let (resolution, life, form) = context.resolve(operation).await?;
    if operation.needs_confirmation(context.rules.mode) && !operation.confirmed() {
        return Err(conflict(
            "confirmation_required",
            "Conferma il calcolo assistito del danno prima di applicarlo.",
        ));
    }
    let physical_dice = if let Operation::DeathSave {
        expected_physical_dice,
        ..
    } = operation
    {
        effects::consume_next_physical_dice(
            &mut context.state,
            CheckScope::Save,
            character,
            expected_physical_dice.as_deref(),
        )?
    } else {
        Vec::new()
    };
    let (revision, abilities_ended, damage_ended, consequence_incapacitated, form_ended) = context
        .save(
            operation,
            resolution.as_ref(),
            life,
            &form,
            !physical_dice.is_empty(),
        )
        .await?;
    if transformation::object::is_effective(&context.state) {
        if form_ended {
            crate::platform::combat::notify_character_object_transition(
                &mut context.tx,
                campaign,
                character,
                true,
                false,
            )
            .await?;
        }
    } else {
        super::concentration::after_hit_points(
            &mut context.tx,
            &context.actor,
            super::concentration::ConcentrationDamage {
                campaign,
                character,
                session: session_id,
                command: command_id,
                total: resolution.as_ref().map_or(0, |result| result.total_damage),
                incapacitated: consequence_incapacitated
                    || matches!(
                        life.state,
                        life::State::Dying | life::State::Stable | life::State::Pending
                    ),
                mode: context.rules.mode,
            },
        )
        .await?;
    }

    let (mut before, mut after) = operation.history(context.rules.mode, resolution.as_ref());
    if !physical_dice.is_empty() {
        after["physicalDice"] = json!(physical_dice);
    }
    if let Some(reaction) = reaction {
        after["damageReaction"] = reaction;
    }
    if resolution.is_some() || !matches!(operation, Operation::ConfigureRules { .. }) {
        before["life"] = json!(context.life);
        after["life"] = json!(life);
    }
    if abilities_ended > 0 {
        after["abilitiesEnded"] = json!(abilities_ended);
    }
    if damage_ended > 0 {
        after["effectsEndedOnDamage"] = json!(damage_ended);
    }
    if form_ended {
        after["transformationEnded"] = json!(true);
    }
    let event_id = record_event(
        &mut context.tx,
        campaign,
        &context.actor,
        GameEvent {
            kind,
            session_id,
            character_id: Some(character),
            command_id: Some(command_id),
            before,
            after,
            disclosure: None,
        },
    )
    .await?;
    let result = serde_json::to_value(CommandOutput {
        command_id,
        event_id,
        revision,
        resolution,
        life,
    })
    .map_err(|_| Problem::internal())?;
    Ok(result)
}

impl Operation {
    pub(in crate::platform) fn attack_source(&self) -> Option<AttackSource> {
        match self {
            Self::Damage {
                provenance: Some(provenance),
                ..
            } => provenance.attack_source,
            _ => None,
        }
    }

    pub(in crate::platform) fn record_attack_source(&mut self, source: AttackSource) {
        if let Self::Damage { provenance, .. } = self {
            provenance
                .get_or_insert_with(DamageProvenance::default)
                .attack_source = Some(source);
        }
    }

    pub(in crate::platform) fn replaces_temporary(&self) -> bool {
        matches!(
            self,
            Self::GrantTemporary { replace: true, .. } | Self::SetTemporary { .. }
        )
    }

    pub(in crate::platform) fn cast_decision(
        &self,
        before: &Value,
        after: &Value,
        damage: &Value,
    ) -> Result<super::HealthDecision> {
        let amount_of = |value: &Value| {
            value
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(Problem::internal)
        };
        match self {
            Self::Heal { amount } => Ok(super::HealthDecision {
                kind: "healing",
                amount: *amount,
                effective: amount_of(&after["current"])?
                    .saturating_sub(amount_of(&before["current"])?),
                damage: None,
            }),
            Self::Damage {
                basis,
                parts,
                override_final: None,
                ..
            } => {
                let amount = parts
                    .iter()
                    .try_fold(0_u32, |sum, part| sum.checked_add(part.amount))
                    .ok_or_else(|| Problem::bad("Totale del danno non valido."))?;
                Ok(super::HealthDecision {
                    kind: "damage",
                    amount,
                    effective: amount_of(damage)?,
                    damage: Some((*basis, parts.iter().map(PartInput::damage_part).collect())),
                })
            }
            _ => Err(Problem::bad(
                "Conferma una cura o un danno finale deciso al tavolo.",
            )),
        }
    }

    pub(in crate::platform) fn kind(&self) -> &'static str {
        match self {
            Self::SetCurrent { .. } => "hp.current_corrected",
            Self::SetMaximum { .. } => "hp.maximum_corrected",
            Self::SetTemporary { .. } => "hp.temporary_corrected",
            Self::Heal { .. } => "hp.healed",
            Self::Damage { .. } => "hp.damaged",
            Self::GrantTemporary { .. } => "hp.temporary_granted",
            Self::ConfigureRules { .. } => "hp.rules_configured",
            Self::DeathSave { .. } => "hp.death_save_recorded",
            Self::CorrectDeathSaves { .. } => "hp.death_saves_corrected",
        }
    }

    fn policy_action(&self) -> policy::Action {
        let action = match self {
            Self::SetCurrent { .. } => HitPointAction::SetCurrent,
            Self::Heal { .. } => HitPointAction::Heal,
            Self::Damage { .. } => HitPointAction::Damage,
            Self::DeathSave { .. } => HitPointAction::DeathSave,
            _ => return policy::Action::CurrentHp,
        };
        policy::Action::HitPoints(action)
    }

    fn requires_dm(&self) -> bool {
        !matches!(
            self,
            Self::SetCurrent { .. }
                | Self::Heal { .. }
                | Self::DeathSave { .. }
                | Self::Damage {
                    override_final: None,
                    provenance: None,
                    ..
                }
        )
    }

    fn critical(&self) -> bool {
        matches!(self, Self::Damage { critical: true, .. })
    }

    pub(in crate::platform) fn needs_confirmation(&self, mode: Mode) -> bool {
        mode == Mode::Assisted
            && matches!(
                self,
                Self::Damage {
                    basis: DamageBasis::Original,
                    override_final: None,
                    ..
                }
            )
    }

    pub(in crate::platform) fn confirmed(&self) -> bool {
        matches!(
            self,
            Self::Damage {
                confirm_assisted: true,
                ..
            }
        )
    }

    pub(in crate::platform) fn defense_provenance(&self) -> Option<&DamageProvenance> {
        match self {
            Self::Damage {
                basis: DamageBasis::Original,
                override_final: None,
                provenance,
                ..
            } => provenance.as_ref(),
            _ => None,
        }
    }

    pub(in crate::platform) fn resolve(
        &self,
        before: HitPoints,
        rules: &Rules,
        qualified_defenses: &[Defense],
        healing_blocked: bool,
    ) -> Result<Option<Resolution>> {
        let healing_prevented =
            healing_blocked && matches!(self, Self::Heal { amount } if *amount > 0);
        let action = match self {
            Self::SetCurrent { current } => Action::CorrectCurrent { current: *current },
            Self::SetMaximum { maximum } => Action::CorrectMaximum { maximum: *maximum },
            Self::SetTemporary { temporary } => Action::CorrectTemporary {
                temporary: *temporary,
            },
            Self::Heal { amount } => Action::Heal {
                amount: if healing_prevented { 0 } else { *amount },
            },
            Self::GrantTemporary { amount, replace } => Action::GrantTemporary {
                amount: *amount,
                choice: if *replace {
                    TemporaryChoice::Replace
                } else {
                    TemporaryChoice::Keep
                },
            },
            Self::Damage {
                basis,
                parts,
                override_final,
                provenance,
                ..
            } => {
                if provenance.as_ref().is_some_and(|source| {
                    source.attack_source == Some(AttackSource::SpellAttack)
                        && source.magical == Some(false)
                }) {
                    return Err(Problem::bad("Un attacco con incantesimo è magico."));
                }
                return damage(
                    before,
                    rules,
                    *basis,
                    parts,
                    override_final.as_deref(),
                    qualified_defenses,
                )
                .map(Some);
            }
            Self::DeathSave { .. } | Self::CorrectDeathSaves { .. } => return Ok(None),
            Self::ConfigureRules { defenses, .. } => {
                validate_defenses(defenses)?;
                return Ok(None);
            }
        };
        resolve(before, &action, rules.mode, &[])
            .map(|mut result| {
                result.healing_prevented = healing_prevented;
                Some(result)
            })
            .map_err(rule_problem)
    }

    pub(in crate::platform) fn history(
        &self,
        previous_mode: Mode,
        resolution: Option<&Resolution>,
    ) -> (Value, Value) {
        if let Self::ConfigureRules { mode, .. } = self {
            // Configured defenses are returned only to an authorized Dungeon Master.
            return (json!({"mode": previous_mode}), json!({"mode": mode}));
        }
        let Some(resolution) = resolution else {
            return (
                json!({}),
                match self {
                    Self::DeathSave { natural, total, .. } => {
                        json!({"natural":natural,"total":total})
                    }
                    _ => json!({}),
                },
            );
        };
        let before = json!({"hitPoints": resolution.before});
        let mut after = json!({"hitPoints": resolution.after});
        if resolution.healing_prevented {
            after["healingPrevented"] = json!(true);
        }
        match self {
            Self::Damage {
                basis,
                override_final,
                provenance,
                ..
            } => {
                after["basis"] = json!(basis);
                after["parts"] = json!(resolution.parts);
                after["totalDamage"] = json!(resolution.total_damage);
                after["absorbedTemporary"] = json!(resolution.absorbed_temporary);
                after["excessDamage"] = json!(resolution.excess_damage);
                after["overridden"] = json!(override_final.is_some());
                after["critical"] = json!(self.critical());
                if *basis == DamageBasis::Original
                    && override_final.is_none()
                    && let Some(source) = provenance
                {
                    let mut attested =
                        json!({"attackSource":source.attack_source,"magical":source.magical});
                    if let Some(silvered) = source.silvered {
                        attested["silvered"] = json!(silvered);
                    }
                    if let Some(adamantine) = source.adamantine {
                        attested["adamantine"] = json!(adamantine);
                    }
                    if let Some(target_light) = source.target_light {
                        attested["targetLight"] = json!(target_light);
                    }
                    after["_damageProvenance"] = attested;
                }
            }
            Self::DeathSave { natural, total, .. } => {
                after["natural"] = json!(natural);
                after["total"] = json!(total);
            }
            Self::Heal { amount } => after["amount"] = json!(amount),
            Self::GrantTemporary { amount, replace } => {
                after["amount"] = json!(amount);
                after["replace"] = json!(replace);
            }
            _ => {}
        }
        (before, after)
    }
}

fn damage(
    before: HitPoints,
    rules: &Rules,
    basis: DamageBasis,
    inputs: &[PartInput],
    override_final: Option<&[u32]>,
    qualified_defenses: &[Defense],
) -> Result<Resolution> {
    if let Some(amounts) = override_final
        && (basis != DamageBasis::Original || amounts.len() != inputs.len())
    {
        return Err(Problem::bad(
            "L'override richiede un valore finale per ogni componente del danno originale.",
        ));
    }
    // One damage event can be entered in several parts per type. Add those
    // parts before applying defenses, preserving order of first appearance.
    let mut subtotals: Vec<(DamagePart, u32)> = Vec::new();
    for (index, input) in inputs.iter().enumerate() {
        let mut next = input.damage_part();
        next.amount = override_final.map_or(next.amount, |amounts| amounts[index]);
        if let Some((part, original)) = subtotals
            .iter_mut()
            .find(|(part, _)| part.damage_type == next.damage_type)
        {
            part.amount = part
                .amount
                .checked_add(next.amount)
                .ok_or_else(|| rule_problem(Error::DamageOverflow))?;
            *original = original
                .checked_add(input.amount)
                .ok_or_else(|| rule_problem(Error::DamageOverflow))?;
        } else {
            subtotals.push((next, input.amount));
        }
    }
    let parts = subtotals.iter().map(|(part, _)| *part).collect();
    let action = Action::Damage {
        basis: if override_final.is_some() {
            DamageBasis::Final
        } else {
            basis
        },
        parts,
    };
    let defenses: Vec<_> = rules
        .defenses
        .iter()
        .copied()
        .map(Defense::from)
        .chain(qualified_defenses.iter().copied())
        .collect();
    let mut result = resolve(before, &action, rules.mode, &defenses).map_err(rule_problem)?;
    if override_final.is_some() {
        for (part, (_, original)) in result.parts.iter_mut().zip(subtotals) {
            part.original_amount = Some(original);
        }
    }
    Ok(result)
}

fn validate_defenses(defenses: &[DefenseInput]) -> Result<()> {
    // One entry for each defense kind and concrete type, including all damage.
    let duplicates = defenses.iter().enumerate().any(|(index, defense)| {
        defenses[..index]
            .iter()
            .any(|other| other.kind == defense.kind && other.damage_type == defense.damage_type)
    });
    if duplicates {
        return Err(Problem::bad(
            "Usa una sola difesa di ciascun genere per tipo di danno.",
        ));
    }
    Ok(())
}

fn conflict(code: &'static str, message: &str) -> Problem {
    Problem::new(StatusCode::CONFLICT, code, message)
}

fn life_problem(error: life::Error) -> Problem {
    match error {
        life::Error::DeathSaveUnavailable => conflict(
            "death_save_unavailable",
            "Il personaggio non può effettuare un tiro salvezza contro morte.",
        ),
        life::Error::InvalidNaturalRoll => {
            Problem::bad("Il risultato naturale del d20 deve essere compreso fra 1 e 20.")
        }
        life::Error::CorrectionUnavailable => conflict(
            "death_save_unavailable",
            "La correzione è disponibile quando il personaggio è a 0 PF e in vita.",
        ),
        life::Error::InvalidCounters => Problem::bad(
            "Registra da 0 a 2 successi o fallimenti. La stabilizzazione azzera i contatori.",
        ),
    }
}

fn rule_problem(error: Error) -> Problem {
    match error {
        Error::InvalidState => Problem::internal(),
        Error::CurrentAboveMaximum => Problem::bad("I PF correnti superano il massimo."),
        Error::ZeroMaximum => Problem::bad("Il massimo dei PF deve essere almeno 1."),
        Error::EmptyDamage => Problem::bad("Indica almeno un componente del danno."),
        Error::DuplicateDamageType => {
            Problem::bad("Indica un solo subtotale per ciascun tipo di danno.")
        }
        Error::OriginalDamageUnavailable => conflict(
            "manual_damage_required",
            "La modalità manuale richiede il danno finale.",
        ),
        Error::UnresolvedDefense => conflict(
            "manual_damage_required",
            "Una difesa richiede una decisione al tavolo. Inserisci il danno finale.",
        ),
        Error::DamageOverflow => Problem::bad("Il totale del danno supera il valore supportato."),
        Error::ZeroTemporaryGrant => {
            Problem::bad("Per concedere PF temporanei, inserisci un valore positivo.")
        }
    }
}

/// The inventory transaction owns the sheet lock and commits its revision.
/// Apply the same healing rules and update death saves in that transaction.
pub(super) async fn apply_item_healing(
    tx: &mut super::Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &mut Value,
    amount: u32,
) -> Result<(Value, Value, bool)> {
    if transformation::object::is_effective(state) {
        return Err(Problem::conflict(
            "L’oggetto richiede un intervento di riparazione.",
        ));
    }
    let before = super::effects::exhaustion::hit_points(state)?;
    let rules: Option<DbJson<Rules>> = sqlx::query_scalar(
        "SELECT configuration FROM grimoria.character_hp_rules WHERE campaign_id=$1 AND character_id=$2",
    ).bind(campaign).bind(character).fetch_optional(&mut **tx).await?;
    let blocked = super::effects::prevents_healing(state.get("effects"))?;
    let result = Operation::Heal { amount }
        .resolve(
            before,
            &rules.map(|DbJson(rules)| rules).unwrap_or_default(),
            &[],
            blocked,
        )?
        .ok_or_else(Problem::internal)?;
    if before.current == 0 && result.after.current > 0 {
        sqlx::query(
            "UPDATE grimoria.character_sheet_lifecycle
                     SET stable=false, death_save_successes=0, death_save_failures=0
                     WHERE character_id=$1 AND death_state='alive'",
        )
        .bind(character)
        .execute(&mut **tx)
        .await?;
    }
    state["hitPoints"]["current"] = json!(result.after.current);
    Ok((json!(before), json!(result.after), result.healing_prevented))
}
