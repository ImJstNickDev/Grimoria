//! A confirmed cast can contribute an effect to several sheets. Il Dungeon
//! Master resolves the declared targets before applying each consequence.
use super::*;
use crate::platform::game::{effects, membership_epoch, require_session};

const PATH: &str = "/api/v1/campaigns/{campaign}/magic/{cast}/effects";

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(PATH, get(view).post(apply))
}

#[derive(sqlx::FromRow)]
struct Cast {
    owner: Uuid,
    epoch: Uuid,
    joined: time::OffsetDateTime,
    character_id: Uuid,
    revision: i32,
    status: String,
    selection: DbJson<Selection>,
    preview: Value,
    spell_release_id: Option<Uuid>,
    encounter_id: Option<Uuid>,
    turn_number: Option<i32>,
}

async fn read(tx: &mut Tx<'_>, campaign: Uuid, cast: Uuid, session: Uuid) -> Result<Cast> {
    let row:Cast=sqlx::query_as("SELECT v.character_id,v.revision,v.status,v.selection,v.preview,v.spell_release_id,v.encounter_id,v.turn_number,
            v.membership_epoch AS epoch,c.account_id AS owner,m.joined_at AS joined
            FROM grimoria.magic_casts v JOIN grimoria.characters c ON c.id=v.character_id
            JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
            WHERE v.campaign_id=$1 AND v.id=$2 AND v.session_id=$3 AND c.status='active' AND m.revoked_at IS NULL")
        .bind(campaign).bind(cast).bind(session).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
    if membership_epoch(campaign, row.owner, row.joined) != row.epoch {
        return Err(Problem::missing());
    }
    Ok(row)
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct RecipientRow {
    character_id: Uuid,
    name: String,
    revision: i32,
    applied: bool,
    #[serde(skip)]
    token: Uuid,
}

impl Cast {
    fn concentration_id(&self) -> Result<Option<Uuid>> {
        serde_json::from_value(self.preview["concentrationAfter"].clone())
            .map_err(|_| Problem::internal())
    }
    async fn available(&self, tx: &mut Tx<'_>, campaign: Uuid) -> Result<bool> {
        if self.spell_release_id.is_none()
            || self.preview.pointer("/option/appliesEffect") != Some(&Value::Bool(true))
            || !matches!(self.status.as_str(), "confirmed" | "resolved")
            || self.selection.reaction_id.is_some()
        {
            return Ok(false);
        }
        let linked = self.concentration_id()?;
        Ok(linked.is_none()
            || concentration::current(tx, campaign, self.character_id).await? == linked)
    }
    async fn recipients(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        cast: Uuid,
    ) -> Result<Vec<RecipientRow>> {
        let rows: Vec<RecipientRow> = sqlx::query_as("SELECT c.id AS character_id,c.name,s.revision,
            grimoria.character_reveal_target(c.reveal_target_id,m.joined_at) AS token,
            EXISTS(SELECT FROM grimoria.magic_cast_effects f WHERE f.cast_id=$2 AND f.character_id=c.id) AS applied
            FROM grimoria.characters c JOIN grimoria.character_sheets s ON s.character_id=c.id
            JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
            JOIN grimoria.accounts a ON a.id=c.account_id
            WHERE c.campaign_id=$1 AND c.status='active' AND m.revoked_at IS NULL AND NOT a.suspended
            ORDER BY c.name,c.id").bind(campaign).bind(cast).fetch_all(&mut **tx).await?;
        let described = self.selection.targets.is_empty()
            || self
                .selection
                .targets
                .iter()
                .any(|t| matches!(t, Target::Description { .. } | Target::Area { .. }));
        Ok(rows
            .into_iter()
            .filter(|row| {
                described
                    || self.selection.targets.iter().any(|t| match t {
                        Target::Caster => row.character_id == self.character_id,
                        Target::Person { id } => row.token == *id,
                        _ => false,
                    })
            })
            .collect())
    }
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
    let cast = read(&mut tx, campaign, id, session).await?;
    let available = cast.available(&mut tx, campaign).await?;
    let targets = if available {
        cast.recipients(&mut tx, campaign, id).await?
    } else {
        Vec::new()
    };
    tx.commit().await?;
    Ok(Json(
        json!({"castRevision":cast.revision,"sessionId":session,"membershipEpoch":actor.membership_epoch,
        "targets":targets,"available":available}),
    ))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Apply {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    expected_revision: i32,
    cast_revision: i32,
    character_id: Uuid,
}

async fn apply(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Apply>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    concentration::lock(&mut tx, campaign).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "magic.effect_applied",
        &(id, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    let cast = read(&mut tx, campaign, id, session).await?;
    let combat = AbilityCombat::read(&mut tx, campaign, cast.character_id, &actor, true).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, input.character_id, &actor, None, true).await?;
    let revision: i32 =
        sqlx::query_scalar("SELECT revision FROM grimoria.magic_casts WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if revision != input.cast_revision
        || revision != cast.revision
        || sheet.revision != input.expected_revision
        || !cast.available(&mut tx, campaign).await?
    {
        return Err(stale());
    }
    let targets = cast.recipients(&mut tx, campaign, id).await?;
    if !targets
        .iter()
        .any(|t| t.character_id == input.character_id && !t.applied)
    {
        return Err(stale());
    }
    let applied = targets.iter().filter(|t| t.applied).count();
    let max = cast
        .preview
        .pointer("/option/targetLimit/maximum")
        .and_then(Value::as_u64);
    if max.is_some_and(|n| applied as u64 >= n) {
        return Err(Problem::conflict(
            "Tutti i destinatari consentiti hanno già ricevuto l’effetto.",
        ));
    }
    let concentration = cast.concentration_id()?;
    // The concentration clock already advances all of its dependants. Other
    // timed effects start at the actual cast boundary, even after a retry.
    let duration = if concentration.is_some() {
        None
    } else if let Some(rounds) = concentration::rounds(&cast.preview["option"]["duration"]) {
        if cast.encounter_id.zip(cast.turn_number)
            != combat.as_ref().and_then(AbilityCombat::casting_boundary)
        {
            return Err(Problem::conflict(
                "Il turno del lancio è terminato. Verifica la durata residua nel pannello Effetti.",
            ));
        }
        Some(combat.as_ref().map_or_else(
            || Duration::unanchored(cast.character_id, rounds),
            |c| c.duration(cast.character_id, rounds),
        ))
    } else {
        None
    };
    let revision = save(&mut tx, campaign, input.character_id, None, None).await?;
    effects::apply_cast_effect(
        &mut tx,
        &actor,
        effects::CastEffect {
            campaign,
            character: input.character_id,
            source: &cast.selection.spell,
            release: cast.spell_release_id.ok_or_else(stale)?,
            session,
            command: meta.command_id,
            duration,
            concentration,
        },
    )
    .await?;
    sqlx::query(
        "INSERT INTO grimoria.magic_cast_effects(cast_id,character_id,effect_id) VALUES($1,$2,$3)",
    )
    .bind(id)
    .bind(input.character_id)
    .bind(meta.command_id)
    .execute(&mut *tx)
    .await?;
    let receipt = json!({"effectId":meta.command_id,"revision":revision,"intentId":id});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}
