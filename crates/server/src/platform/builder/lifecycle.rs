use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
};
use grimoria_compendium::builder::BuilderInput;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::storage::{self, Sheet, Viewer};
use crate::platform::{
    Problem, Result,
    events::{audit, changed_for, invalidate},
    game::{self, GameEvent},
};

type Tx<'a> = Transaction<'a, Postgres>;

mod advancement;
mod state;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/death",
            post(death),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/advancement/unlock",
            post(unlock),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/advancement/preview",
            post(advancement::preview),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/advancement/complete",
            post(advancement::complete),
        )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum DeathState {
    #[default]
    Alive,
    Pending,
    Finalized,
}

impl DeathState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Alive => "alive",
            Self::Pending => "pending",
            Self::Finalized => "finalized",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Advancement {
    id: Uuid,
    from_level: u8,
    to_level: u8,
}

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Lifecycle {
    pub(super) death_state: DeathState,
    pub(super) advancement: Option<Advancement>,
}

pub(super) async fn view(tx: &mut Tx<'_>, character: Uuid) -> Result<Lifecycle> {
    let row: Option<(String, Option<Uuid>, Option<i16>)> = sqlx::query_as(
        "SELECT death_state, advancement_id, advancement_from_level
        FROM grimoria.character_sheet_lifecycle WHERE character_id = $1",
    )
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((death_state, id, from_level)) = row else {
        return Ok(Lifecycle::default());
    };
    let death_state = match death_state.as_str() {
        "alive" => DeathState::Alive,
        "pending" => DeathState::Pending,
        "finalized" => DeathState::Finalized,
        _ => return Err(Problem::internal()),
    };
    let advancement = id.zip(from_level).map(|(id, from_level)| Advancement {
        id,
        from_level: from_level as u8,
        to_level: from_level as u8 + 1,
    });
    Ok(Lifecycle {
        death_state,
        advancement,
    })
}

async fn save(tx: &mut Tx<'_>, character: Uuid, lifecycle: &Lifecycle) -> Result<()> {
    sqlx::query(
        "INSERT INTO grimoria.character_sheet_lifecycle
            (character_id, death_state, advancement_id, advancement_from_level)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (character_id) DO UPDATE SET death_state = EXCLUDED.death_state,
            advancement_id = EXCLUDED.advancement_id,
            advancement_from_level = EXCLUDED.advancement_from_level",
    )
    .bind(character)
    .bind(lifecycle.death_state.as_str())
    .bind(lifecycle.advancement.map(|advancement| advancement.id))
    .bind(
        lifecycle
            .advancement
            .map(|advancement| i16::from(advancement.from_level)),
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct LockedSheet {
    account_id: Uuid,
    status: String,
    revision: i32,
    mode: String,
    build: sqlx::types::Json<BuilderInput>,
    state: Value,
    origin_rules: Option<String>,
}

struct Command<'a> {
    tx: Tx<'a>,
    viewer: Viewer,
    campaign: Uuid,
    character: Uuid,
    sheet: LockedSheet,
    lifecycle: Lifecycle,
}

impl<'a> Command<'a> {
    async fn begin(
        pool: &'a PgPool,
        headers: &HeaderMap,
        campaign: Uuid,
        character: Uuid,
        dm_command: bool,
    ) -> Result<Self> {
        let (tx, viewer) = storage::context(pool, headers, campaign).await?;
        Self::with_viewer(tx, viewer, campaign, character, dm_command).await
    }

    async fn with_viewer(
        mut tx: Tx<'a>,
        viewer: Viewer,
        campaign: Uuid,
        character: Uuid,
        dm_command: bool,
    ) -> Result<Self> {
        if viewer.is_dm != dm_command {
            return Err(Problem::forbidden());
        }
        let sheet = sqlx::query_as(
            "SELECT c.account_id, c.status, s.revision, s.mode, s.build, s.state,
                    s.evaluation->>'originRules' AS origin_rules
            FROM grimoria.characters c JOIN grimoria.character_sheets s
                ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
            WHERE c.campaign_id = $1 AND c.id = $2
                AND ($3 OR c.account_id = $4)
            FOR UPDATE OF c, s",
        )
        .bind(campaign)
        .bind(character)
        .bind(viewer.is_dm)
        .bind(viewer.account)
        .fetch_one(&mut *tx)
        .await?;
        let lifecycle = view(&mut tx, character).await?;
        Ok(Self {
            tx,
            viewer,
            campaign,
            character,
            sheet,
            lifecycle,
        })
    }

    fn ensure_active(&self) -> Result<()> {
        if self.sheet.status != "active" {
            return Err(Problem::conflict("La scheda deve essere attiva."));
        }
        Ok(())
    }

    fn ensure_alive(&self) -> Result<()> {
        self.ensure_active()?;
        if self.lifecycle.death_state != DeathState::Alive {
            return Err(Problem::conflict(
                "La morte del personaggio è in attesa di una decisione.",
            ));
        }
        Ok(())
    }

    async fn replay(
        &mut self,
        revision: i32,
        action: &str,
        request_key: Option<&str>,
    ) -> Result<bool> {
        if self.sheet.revision == revision {
            return Ok(false);
        }
        let Some(result_revision) = revision
            .checked_add(1)
            .filter(|rev| *rev <= self.sheet.revision)
        else {
            return Err(stale_revision());
        };
        let recorded: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM grimoria.character_sheet_history
                WHERE campaign_id = $1 AND character_id = $2 AND revision = $3
                    AND actor_id = $4 AND action = $5
                    AND details ->> 'requestKey' IS NOT DISTINCT FROM $6)",
        )
        .bind(self.campaign)
        .bind(self.character)
        .bind(result_revision)
        .bind(self.viewer.account)
        .bind(action)
        .bind(request_key)
        .fetch_one(&mut *self.tx)
        .await?;
        if !recorded {
            return Err(stale_revision());
        }
        Ok(true)
    }

    async fn record(&mut self, action: &str, details: Value, public: bool) -> Result<()> {
        save(&mut self.tx, self.character, &self.lifecycle).await?;
        let revision: i32 = sqlx::query_scalar(
            "UPDATE grimoria.character_sheets SET revision = revision + 1,
                updated_at = clock_timestamp()
            WHERE campaign_id = $1 AND character_id = $2 RETURNING revision",
        )
        .bind(self.campaign)
        .bind(self.character)
        .fetch_one(&mut *self.tx)
        .await?;
        storage::append_history(
            &mut self.tx,
            self.campaign,
            self.character,
            revision,
            self.viewer.account,
            action,
            details,
        )
        .await?;
        audit(
            &mut self.tx,
            self.viewer.account,
            Some(self.campaign),
            action,
            self.character,
        )
        .await?;
        if public {
            invalidate(&mut self.tx, self.campaign).await?;
        } else {
            let recipients: Vec<Uuid> = sqlx::query_scalar(
                "SELECT m.account_id FROM grimoria.memberships m
                JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
                WHERE m.campaign_id = $1 AND m.revoked_at IS NULL
                    AND (m.role = 'dm' OR m.account_id = $2)
                ORDER BY m.account_id",
            )
            .bind(self.campaign)
            .bind(self.sheet.account_id)
            .fetch_all(&mut *self.tx)
            .await?;
            for recipient in recipients {
                changed_for(
                    &mut self.tx,
                    self.campaign,
                    recipient,
                    "character.sheet_changed",
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn response(mut self) -> Result<Json<Sheet>> {
        let sheet = storage::sheet(
            &mut self.tx,
            self.campaign,
            self.viewer.account,
            self.viewer.is_dm,
            self.character,
        )
        .await?;
        self.tx.commit().await?;
        Ok(Json(sheet))
    }
}

fn stale_revision() -> Problem {
    Problem::conflict("La scheda è stata aggiornata. Riaprila per riprovare.")
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum DeathAction {
    Declare,
    Reverse,
    Finalize,
}

impl DeathAction {
    fn action(&self) -> &'static str {
        match self {
            Self::Declare => "character.death.declare",
            Self::Reverse => "character.death.reverse",
            Self::Finalize => "character.death.finalize",
        }
    }

    fn next_state(&self, current: DeathState) -> Result<DeathState> {
        match (self, current) {
            (Self::Declare, DeathState::Alive | DeathState::Pending) => Ok(DeathState::Pending),
            (Self::Reverse, DeathState::Pending | DeathState::Alive) => Ok(DeathState::Alive),
            (Self::Finalize, DeathState::Pending | DeathState::Finalized) => {
                Ok(DeathState::Finalized)
            }
            (_, DeathState::Finalized) => Err(Problem::conflict("La morte è già definitiva.")),
            (Self::Finalize, DeathState::Alive) => Err(Problem::conflict(
                "Dichiara la morte prima di finalizzarla.",
            )),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeathInput {
    revision: i32,
    action: DeathAction,
}

async fn death(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<DeathInput>,
) -> Result<Json<Sheet>> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    if !viewer.is_dm {
        return Err(Problem::forbidden());
    }
    game::concentration::lock(&mut tx, campaign).await?;
    let mut command = Command::with_viewer(tx, viewer, campaign, character, true).await?;
    let action = input.action.action();
    if command.replay(input.revision, action, None).await? {
        return command.response().await;
    }
    let previous = command.lifecycle.death_state;
    let next = input.action.next_state(previous)?;
    if next == previous {
        return command.response().await;
    }
    command.ensure_active()?;
    if next == DeathState::Alive {
        if game::effects::exhaustion::level(&command.sheet.state)? == Some(6) {
            return Err(Problem::conflict(
                "Correggi l’Esaurimento prima di annullare la morte.",
            ));
        }
        sqlx::query(
            "UPDATE grimoria.character_sheet_lifecycle
             SET death_save_successes = 0, death_save_failures = 0, stable = false
             WHERE character_id = $1",
        )
        .bind(character)
        .execute(&mut *command.tx)
        .await?;
    }
    command.lifecycle.death_state = next;
    let form_ended =
        next != DeathState::Alive && game::transformation::end_on_death(&mut command.sheet.state)?;
    let finalized = next == DeathState::Finalized;
    let canceled = if finalized {
        game::inventory::end_attunements_on_death(
            &mut command.tx,
            campaign,
            character,
            command.sheet.account_id,
        )
        .await?;
        game::effects::prune_item_control_effects(
            &mut command.tx,
            campaign,
            character,
            &mut command.sheet.state,
        )
        .await?;
        sqlx::query(
            "UPDATE grimoria.characters SET status = 'archived' WHERE campaign_id = $1 AND id = $2",
        )
        .bind(campaign)
        .bind(character)
        .execute(&mut *command.tx)
        .await?;
        command.lifecycle.advancement.take()
    } else {
        None
    };
    if form_ended {
        sqlx::query("UPDATE grimoria.character_sheets SET state=$3 WHERE campaign_id=$1 AND character_id=$2")
            .bind(campaign)
            .bind(character)
            .bind(&command.sheet.state)
            .execute(&mut *command.tx)
            .await?;
    }
    command
        .record(
            action,
            json!({"from":previous,"to":next,"canceledAdvancement":canceled}),
            finalized,
        )
        .await?;
    let actor = game::enroll(&mut command.tx, campaign, command.viewer.account, true).await?;
    let session_id = game::live_session(&mut command.tx, campaign).await?;
    if next != DeathState::Alive
        && let Some(id) = game::concentration::current(&mut command.tx, campaign, character).await?
    {
        game::concentration::finish(
            &mut command.tx,
            &actor,
            game::concentration::End {
                campaign,
                character,
                id,
                session: session_id,
                command: Uuid::new_v4(),
                reason: "incapacitated",
                bump_caster: false,
            },
        )
        .await?;
    }
    let death_event = game::record_event(
        &mut command.tx,
        campaign,
        &actor,
        GameEvent {
            kind: action,
            session_id,
            character_id: Some(character),
            command_id: None,
            before: json!({"deathState": previous, "status": command.sheet.status}),
            after: json!({"deathState": next, "status": if finalized { "archived" } else { "active" }}),
            disclosure: None,
        },
    )
    .await?;
    if finalized {
        crate::platform::combat::bound_creature_bearer_finalized(
            &mut command.tx,
            campaign,
            &actor,
            character,
            death_event,
        )
        .await?;
    }
    command.response().await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnlockInput {
    revision: i32,
}

async fn unlock(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<UnlockInput>,
) -> Result<Json<Sheet>> {
    const ACTION: &str = "character.advancement.unlock";
    let mut command = Command::begin(&pool, &headers, campaign, character, true).await?;
    crate::platform::catalog::provenance::ensure_safe(&mut command.tx, campaign).await?;
    if command.replay(input.revision, ACTION, None).await? {
        return command.response().await;
    }
    command.ensure_alive()?;
    if command.lifecycle.advancement.is_some() {
        return command.response().await;
    }
    let from_level = sheet_level(&command.sheet.state)?;
    if from_level == 20 {
        return Err(Problem::conflict(
            "Il personaggio ha già raggiunto il livello massimo.",
        ));
    }
    let advancement = Advancement {
        id: Uuid::new_v4(),
        from_level,
        to_level: from_level + 1,
    };
    command.lifecycle.advancement = Some(advancement);
    command
        .record(ACTION, json!({"advancement":advancement}), false)
        .await?;
    command.response().await
}

fn sheet_level(state: &Value) -> Result<u8> {
    state["level"]
        .as_u64()
        .filter(|level| (1..=20).contains(level))
        .map(|level| level as u8)
        .ok_or_else(Problem::internal)
}
