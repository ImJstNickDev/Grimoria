use super::{consequences, *};
use crate::platform::{
    builder::storage::attack_armor_context,
    combat::{CastAttackCreature, visible_cast_attack_creatures},
    game::{enroll, equipment::attack_redirection, require_session},
};
use grimoria_compendium::rules::AttackMode;

const PATH: &str = "/api/v1/campaigns/{campaign}/magic/{cast}/attack-defense";

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(PATH, get(view).post(apply))
}

#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Person {
    character_id: Uuid,
    name: String,
    #[serde(skip)]
    token: Uuid,
}

async fn people(tx: &mut Tx<'_>, campaign: Uuid, caster: Uuid) -> Result<Vec<Person>> {
    Ok(sqlx::query_as(
        "SELECT c.id AS character_id,c.name,grimoria.character_reveal_target(c.reveal_target_id,m.joined_at) AS token
         FROM grimoria.characters c JOIN grimoria.memberships m
         ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
         JOIN grimoria.accounts a ON a.id=c.account_id AND NOT a.suspended
         WHERE c.campaign_id=$1 AND c.status='active' AND c.id<>$2
           AND m.role='player' AND m.revoked_at IS NULL
         ORDER BY c.name,c.id",
    )
    .bind(campaign).bind(caster).fetch_all(&mut **tx).await?)
}

#[derive(Clone, Copy)]
enum Recipient<'a> {
    Character(&'a Person),
    Creature(&'a CastAttackCreature),
}

impl Recipient<'_> {
    fn character_id(self) -> Option<Uuid> {
        match self {
            Self::Character(person) => Some(person.character_id),
            Self::Creature(_) => None,
        }
    }

    fn view(self) -> Value {
        match self {
            Self::Character(person) => {
                json!({"kind":"character","characterId":person.character_id,"name":person.name})
            }
            Self::Creature(creature) => {
                json!({"kind":"creature","id":creature.id,"name":creature.name})
            }
        }
    }

    fn selection(self) -> Target {
        match self {
            Self::Character(person) => Target::Person { id: person.token },
            Self::Creature(creature) => Target::Creature { id: creature.id },
        }
    }
}

fn target<'a>(
    selected: &Target,
    people: &'a [Person],
    creatures: &'a [CastAttackCreature],
) -> Option<Recipient<'a>> {
    match selected {
        Target::Person { id } => people
            .iter()
            .find(|person| person.token == *id)
            .map(Recipient::Character),
        Target::Creature { id } => creatures
            .iter()
            .find(|creature| creature.matches_declared(*id))
            .map(Recipient::Creature),
        _ => None,
    }
}

async fn creatures(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    cast: &consequences::Cast,
) -> Result<Vec<CastAttackCreature>> {
    if !cast
        .selection
        .targets
        .iter()
        .any(|target| matches!(target, Target::Creature { .. } | Target::Description { .. }))
    {
        return Ok(Vec::new());
    }
    let caster = enroll(tx, campaign, cast.owner, false).await?;
    visible_cast_attack_creatures(tx, campaign, session, cast.character_id, &caster).await
}

async fn open(tx: &mut Tx<'_>, cast_id: Uuid, cast: &consequences::Cast) -> Result<bool> {
    Ok(cast.legal_target()
        && cast.awaits_attack()
        && !sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.magic_cast_effects WHERE cast_id=$1)
                 OR EXISTS(SELECT FROM grimoria.magic_cast_creature_effects WHERE cast_id=$1)
                 OR EXISTS(SELECT FROM grimoria.magic_hit_point_results WHERE cast_id=$1)",
        )
        .bind(cast_id)
        .fetch_one(&mut **tx)
        .await?)
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, cast_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
    let session = live_session(&mut tx, campaign)
        .await?
        .ok_or_else(Problem::missing)?;
    let cast = consequences::read(&mut tx, campaign, cast_id, session).await?;
    let mut recipients = Vec::new();
    let mut candidates = Vec::new();
    let mut visible_creatures = Vec::new();
    if open(&mut tx, cast_id, &cast).await? {
        candidates = people(&mut tx, campaign, cast.character_id).await?;
        let creatures = creatures(&mut tx, campaign, session, &cast).await?;
        visible_creatures = creatures
            .iter()
            .map(|creature| Recipient::Creature(creature).view())
            .collect();
        recipients = cast
            .selection
            .targets
            .iter()
            .enumerate()
            .filter_map(|(index, selected)| {
                let mut view = match selected {
                    Target::Description { text } => {
                        json!({"kind":"description","name":text})
                    }
                    _ => target(selected, &candidates, &creatures)?.view(),
                };
                let redirected = cast.preview["redirectedAttackTargets"]
                    .as_array()
                    .is_some_and(|indexes| {
                        indexes
                            .iter()
                            .any(|entry| entry.as_u64() == Some(index as u64))
                    });
                view["index"] = json!(index);
                view["redirected"] = json!(redirected);
                Some(view)
            })
            .collect();
    }
    tx.commit().await?;
    Ok(Json(
        json!({"sessionId":session,"membershipEpoch":actor.membership_epoch,
        "castRevision":cast.revision,"targets":recipients,"candidates":candidates,"creatures":visible_creatures}),
    ))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Apply {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    cast_revision: i32,
    target_index: usize,
    attested_target: Option<AttestedTarget>,
    attack_mode: AttackMode,
    target_shield_held: Option<bool>,
    redirect: Option<attack_redirection::Declaration>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum AttestedTarget {
    Character { id: Uuid, within_range: bool },
    Creature { id: Uuid, within_range: bool },
}

impl AttestedTarget {
    fn within_range(self) -> bool {
        match self {
            Self::Character { within_range, .. } | Self::Creature { within_range, .. } => {
                within_range
            }
        }
    }
}

async fn apply(
    State(pool): State<PgPool>,
    Path((campaign, cast_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Apply>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "magic.attack_defense",
        &(cast_id, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(done));
    }
    concentration::lock(&mut tx, campaign).await?;
    sqlx::query("SELECT id FROM grimoria.magic_casts WHERE (campaign_id,id,session_id)=($1,$2,$3) FOR UPDATE")
        .bind(campaign).bind(cast_id).bind(session).fetch_one(&mut *tx).await?;
    let mut cast = consequences::read(&mut tx, campaign, cast_id, session).await?;
    if cast.revision != input.cast_revision || !open(&mut tx, cast_id, &cast).await? {
        return Err(Problem::conflict(
            "L’attacco dell’incantesimo ha già un esito o è cambiato.",
        ));
    }
    let candidates = people(&mut tx, campaign, cast.character_id).await?;
    let creatures = creatures(&mut tx, campaign, session, &cast).await?;
    let selected = cast
        .selection
        .targets
        .get(input.target_index)
        .ok_or_else(Problem::missing)?;
    if input
        .attested_target
        .is_some_and(|target| !target.within_range())
    {
        return Err(Problem::bad(
            "Attesta che il bersaglio rientra nella portata dell’incantesimo.",
        ));
    }
    let original = match (selected, input.attested_target) {
        (Target::Description { .. }, Some(AttestedTarget::Character { id, .. })) => candidates
            .iter()
            .find(|person| person.character_id == id)
            .map(Recipient::Character),
        (Target::Description { .. }, Some(AttestedTarget::Creature { id, .. })) => creatures
            .iter()
            .find(|creature| creature.id == id)
            .map(Recipient::Creature),
        (Target::Description { .. }, None) => {
            return Err(Problem::bad(
                "Attesta il bersaglio prima di risolvere l’attacco.",
            ));
        }
        (_, Some(_)) => return Err(Problem::bad("Il lancio indica già un bersaglio specifico.")),
        (_, None) => target(selected, &candidates, &creatures),
    }
    .ok_or_else(Problem::missing)?;
    let (defender, shield_held) = if let Some(redirect) = &input.redirect {
        let redirected = cast.preview["redirectedAttackTargets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if redirected
            .iter()
            .any(|index| index.as_u64() == Some(input.target_index as u64))
        {
            return Err(Problem::conflict(
                "L’attacco a quel bersaglio è già stato deviato.",
            ));
        }
        let interceptor = candidates
            .iter()
            .find(|person| person.character_id == redirect.character_id)
            .ok_or_else(Problem::missing)?;
        attack_redirection::apply(&mut tx, campaign, session, &actor, attack_redirection::Attack {
            mode: Some(input.attack_mode),
            attacker_id: cast.character_id,
            original_character_id: original.character_id(),
            original_target: json!({"target":original.view(),"castId":cast_id,"targetIndex":input.target_index}),
            command_id: meta.command_id,
        }, redirect).await?;
        let mut indexes = redirected;
        indexes.push(json!(input.target_index));
        cast.preview["redirectedAttackTargets"] = json!(indexes);
        (Recipient::Character(interceptor), Some(true))
    } else {
        (original, input.target_shield_held)
    };
    if input.attested_target.is_some() {
        record_event(&mut tx, campaign, &actor, GameEvent {
            kind: "magic.attack_target_attested",
            session_id: Some(session),
            character_id: None,
            command_id: Some(meta.command_id),
            before: json!({"castId":cast_id,"targetIndex":input.target_index,"_dmDetails":true}),
            after: json!({"target":original.view(),"withinRange":true,"_dmDetails":true}),
            disclosure: None,
        }).await?;
    }
    if input.attested_target.is_some() || input.redirect.is_some() {
        cast.selection.targets[input.target_index] = defender.selection();
        cast.revision = sqlx::query_scalar(
            "UPDATE grimoria.magic_casts SET selection=$2,preview=$3,revision=revision+1,updated_at=clock_timestamp()
             WHERE id=$1 RETURNING revision"
        )
        .bind(cast_id).bind(DbJson(&cast.selection.0)).bind(&cast.preview)
        .fetch_one(&mut *tx).await?;
        changed_for_character(&mut tx, campaign, cast.owner, "magic.changed").await?;
    }
    let armor = if let Some(character) = defender.character_id() {
        attack_armor_context(
            &mut tx,
            campaign,
            &actor,
            character,
            input.attack_mode,
            shield_held,
        )
        .await?
    } else {
        None
    };
    let done =
        json!({"castRevision":cast.revision,"target":defender.view(),"contextualArmorClass":armor});
    complete(&mut tx, campaign, &actor, &meta, &done).await?;
    tx.commit().await?;
    Ok(Json(done))
}
