//! Authoritative hit point commands for existing character sheets.

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use grimoria_compendium::hit_points::{
    Action, Applicability, DamageBasis, DamagePart, DamageType, Defense, DefenseKind, Error,
    HitPoints, Mode, Resolution, TemporaryChoice, resolve,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool, Postgres, Transaction, types::Json as DbJson};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, begin, changed_for_character, complete,
    policy::{self, CharacterAccess, HitPointAction},
    record_event, require_enrollment, reserve,
};
use crate::platform::{Problem, Result, options::require_module_tx};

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
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    revision: i32,
    membership_epoch: Uuid,
    session_id: Option<Uuid>,
    hit_points: HitPoints,
    mode: Mode,
    capabilities: Capabilities,
    #[serde(skip_serializing_if = "Option::is_none")]
    defenses: Option<Vec<DefenseInput>>,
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
    operation: Operation,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    revision: i32,
    requires_confirmation: bool,
    resolution: Option<Resolution>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandOutput {
    command_id: Uuid,
    event_id: Uuid,
    revision: i32,
    resolution: Option<Resolution>,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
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
        #[serde(default)]
        confirm_assisted: bool,
        override_final: Option<Vec<u32>>,
    },
    GrantTemporary {
        amount: u32,
        #[serde(default)]
        replace: bool,
    },
    ConfigureRules {
        mode: Mode,
        defenses: Vec<DefenseInput>,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PartInput {
    #[serde(rename = "type")]
    damage_type: PartType,
    amount: u32,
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
struct Rules {
    mode: Mode,
    defenses: Vec<DefenseInput>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DefenseInput {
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
        let (mut tx, actor) = begin(pool, headers, campaign).await?;
        require_module_tx(&mut tx, campaign, "character-builder").await?;
        let lock = if write {
            "FOR UPDATE OF c, s"
        } else {
            "FOR SHARE OF c, s"
        };
        let (account_id, active, revision, DbJson(hit_points)): (Uuid, bool, i32, DbJson<HitPoints>) =
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT c.account_id, c.status = 'active', s.revision, s.state -> 'hitPoints'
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
        let (alive, rules): (bool, Option<DbJson<Rules>>) = sqlx::query_as(
            "SELECT COALESCE((SELECT death_state = 'alive' FROM grimoria.character_sheet_lifecycle
                             WHERE character_id = $1), true),
                    (SELECT configuration FROM grimoria.character_hp_rules
                     WHERE character_id = $1 AND campaign_id = $2)",
        )
        .bind(character)
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
        Ok(Self {
            tx,
            actor,
            campaign,
            character: CharacterAccess {
                id: character,
                account_id,
                active,
                alive,
            },
            revision,
            hit_points,
            rules: rules.map(|DbJson(rules)| rules).unwrap_or_default(),
        })
    }

    async fn authorize(
        &mut self,
        operation: &Operation,
        session: Option<Uuid>,
    ) -> Result<Option<Uuid>> {
        if operation.requires_dm() && !self.actor.is_dm {
            return Err(Problem::forbidden());
        }
        policy::authorize(
            &mut self.tx,
            self.campaign,
            &self.actor,
            &self.character,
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

    async fn save(
        &mut self,
        operation: &Operation,
        resolution: Option<&Resolution>,
    ) -> Result<i32> {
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
        }
        Ok(sqlx::query_scalar(
            "UPDATE grimoria.character_sheets
             SET state = CASE WHEN $3::jsonb IS NULL THEN state
                     ELSE jsonb_set(state, '{hitPoints}', (state -> 'hitPoints') || $3, false) END,
                 revision = revision + 1, updated_at = clock_timestamp()
             WHERE campaign_id = $1 AND character_id = $2
             RETURNING revision",
        )
        .bind(self.campaign)
        .bind(self.character.id)
        .bind(resolution.map(|value| DbJson(&value.after)))
        .fetch_one(&mut *self.tx)
        .await?)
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
    let view = View {
        revision: context.revision,
        membership_epoch: context.actor.membership_epoch,
        session_id: effective.session_id,
        hit_points: context.hit_points,
        mode: context.rules.mode,
        capabilities: Capabilities {
            edit_current: permission.set_current,
            apply_healing: permission.heal,
            apply_damage: permission.damage,
            edit_maximum: manage_hp,
            edit_temporary: manage_hp,
            grant_temporary: manage_hp,
            configure_rules: manage_hp,
            override_damage: manage_hp,
        },
        defenses: context.actor.is_dm.then_some(context.rules.defenses),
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
        .authorize(&input.operation, input.expected_session_id)
        .await?;
    require_enrollment(&context.actor, input.expected_membership_epoch)?;
    context.require_revision(input.expected_revision)?;
    let result = Preview {
        revision: context.revision,
        requires_confirmation: input.operation.needs_confirmation(context.rules.mode),
        resolution: input
            .operation
            .resolve(context.hit_points, &context.rules)?,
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
    let Json(input) = input.map_err(|_| Problem::bad("Controlla i dati del comando PF."))?;
    let mut context = HpContext::open(&pool, &headers, campaign, character, true).await?;
    let session_id = context
        .authorize(&input.operation, input.expected_session_id)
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
    let resolution = input
        .operation
        .resolve(context.hit_points, &context.rules)?;
    if input.operation.needs_confirmation(context.rules.mode) && !input.operation.confirmed() {
        return Err(conflict(
            "confirmation_required",
            "Conferma il calcolo assistito del danno prima di applicarlo.",
        ));
    }
    let revision = context.save(&input.operation, resolution.as_ref()).await?;
    let (before, after) = input
        .operation
        .history(context.rules.mode, resolution.as_ref());
    let event_id = record_event(
        &mut context.tx,
        campaign,
        &context.actor,
        GameEvent {
            kind,
            session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before,
            after,
            disclosure: None,
        },
    )
    .await?;
    let result = serde_json::to_value(CommandOutput {
        command_id: meta.command_id,
        event_id,
        revision,
        resolution,
    })
    .map_err(|_| Problem::internal())?;
    complete(&mut context.tx, campaign, &context.actor, &meta, &result).await?;
    changed_for_character(
        &mut context.tx,
        campaign,
        context.character.account_id,
        "character.sheet_changed",
    )
    .await?;
    context.tx.commit().await?;
    Ok(Json(result))
}

impl Operation {
    fn kind(&self) -> &'static str {
        match self {
            Self::SetCurrent { .. } => "hp.current_corrected",
            Self::SetMaximum { .. } => "hp.maximum_corrected",
            Self::SetTemporary { .. } => "hp.temporary_corrected",
            Self::Heal { .. } => "hp.healed",
            Self::Damage { .. } => "hp.damaged",
            Self::GrantTemporary { .. } => "hp.temporary_granted",
            Self::ConfigureRules { .. } => "hp.rules_configured",
        }
    }

    fn policy_action(&self) -> policy::Action {
        let action = match self {
            Self::SetCurrent { .. } => HitPointAction::SetCurrent,
            Self::Heal { .. } => HitPointAction::Heal,
            Self::Damage { .. } => HitPointAction::Damage,
            _ => return policy::Action::CurrentHp,
        };
        policy::Action::HitPoints(action)
    }

    fn requires_dm(&self) -> bool {
        !matches!(
            self,
            Self::SetCurrent { .. }
                | Self::Heal { .. }
                | Self::Damage {
                    override_final: None,
                    ..
                }
        )
    }

    fn needs_confirmation(&self, mode: Mode) -> bool {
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

    fn confirmed(&self) -> bool {
        matches!(
            self,
            Self::Damage {
                confirm_assisted: true,
                ..
            }
        )
    }

    fn resolve(&self, before: HitPoints, rules: &Rules) -> Result<Option<Resolution>> {
        let action = match self {
            Self::SetCurrent { current } => Action::CorrectCurrent { current: *current },
            Self::SetMaximum { maximum } => Action::CorrectMaximum { maximum: *maximum },
            Self::SetTemporary { temporary } => Action::CorrectTemporary {
                temporary: *temporary,
            },
            Self::Heal { amount } => Action::Heal { amount: *amount },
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
                ..
            } => {
                return damage(before, rules, *basis, parts, override_final.as_deref()).map(Some);
            }
            Self::ConfigureRules { defenses, .. } => {
                validate_defenses(defenses)?;
                return Ok(None);
            }
        };
        resolve(before, &action, rules.mode, &[])
            .map(Some)
            .map_err(rule_problem)
    }

    fn history(&self, previous_mode: Mode, resolution: Option<&Resolution>) -> (Value, Value) {
        let Some(resolution) = resolution else {
            let Self::ConfigureRules { mode, .. } = self else {
                unreachable!()
            };
            // The sheet owner can see the current calculation mode. Configured
            // defenses are returned only to an authorized Dungeon Master.
            return (json!({"mode": previous_mode}), json!({"mode": mode}));
        };
        let before = json!({"hitPoints": resolution.before});
        let mut after = json!({"hitPoints": resolution.after});
        match self {
            Self::Damage {
                basis,
                override_final,
                ..
            } => {
                after["basis"] = json!(basis);
                after["parts"] = json!(resolution.parts);
                after["totalDamage"] = json!(resolution.total_damage);
                after["absorbedTemporary"] = json!(resolution.absorbed_temporary);
                after["excessDamage"] = json!(resolution.excess_damage);
                after["overridden"] = json!(override_final.is_some());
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
) -> Result<Resolution> {
    if let Some(amounts) = override_final
        && (basis != DamageBasis::Original || amounts.len() != inputs.len())
    {
        return Err(Problem::bad(
            "L'override richiede un valore finale per ogni componente del danno originale.",
        ));
    }
    let parts = inputs
        .iter()
        .enumerate()
        .map(|(index, input)| DamagePart {
            amount: override_final.map_or(input.amount, |amounts| amounts[index]),
            damage_type: input.damage_type.typed(),
        })
        .collect();
    let action = Action::Damage {
        basis: if override_final.is_some() {
            DamageBasis::Final
        } else {
            basis
        },
        parts,
    };
    let defenses: Vec<_> = rules.defenses.iter().copied().map(Defense::from).collect();
    let mut result = resolve(before, &action, rules.mode, &defenses).map_err(rule_problem)?;
    if override_final.is_some() {
        for (part, input) in result.parts.iter_mut().zip(inputs) {
            part.original_amount = Some(input.amount);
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
