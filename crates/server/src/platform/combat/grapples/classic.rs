//! PHB 2014 opposed escape from an explicitly linked table-adjudicated grapple.
use super::*;
use grimoria_compendium::builder::EntryRef;

pub(in crate::platform::combat) const ATTEMPT: &str = "classicGrappleEscapeAttempt";
const GRAPPLE: &str = "action.phb-2014.grapple";
const ESCAPE: &str = "action.phb-2014.escape-a-grapple";
const CONDITION: &str = "condition.phb-2014.condition-grappled";
const PACK: &str = "official.phb-2014";
const VERSION: &str = "1.6.0-alpha.12.consolidated.1";
const REVISION: i32 = 13;

fn condition_reference() -> EntryRef {
    EntryRef {
        pack_id: PACK.to_owned(),
        pack_version: VERSION.to_owned(),
        entry_id: CONDITION.to_owned(),
        revision: REVISION,
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Source {
    release_id: Uuid,
    revision: i32,
    entry_id: String,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ClassicLink {
    grapple: Source,
    pub(super) escape: Source,
    condition: EntryRef,
    condition_release: Uuid,
}

impl ClassicLink {
    pub(super) fn matches(&self, effects: &game::effects::combat::Effects, effect: Uuid) -> bool {
        effects.pinned_grappled_condition(effect, self.condition_release, &self.condition)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::combat) struct Sources {
    #[serde(flatten)]
    origin: ClassicLink,
    name: String,
}

fn entry_source(entry_id: String, release_id: Uuid, revision: i32) -> Source {
    Source {
        entry_id,
        release_id,
        revision,
    }
}

pub(in crate::platform::combat) async fn sources(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
) -> Result<Vec<Sources>> {
    let rows: Vec<ProfileRow> = sqlx::query_as(include_str!("escape_profiles.sql"))
        .bind(context.campaign)
        .bind(context.actor.account_id)
        .fetch_all(&mut **tx)
        .await?;
    let mut profiles: Vec<_> = rows.into_iter().map(ProfileRow::profile).collect();
    if let Some(legacy) = legacy_profile(tx, context).await?
        && !profiles
            .iter()
            .any(|row| row.origin.escape == legacy.origin.escape)
    {
        profiles.push(legacy);
    }
    Ok(profiles)
}

#[derive(sqlx::FromRow)]
struct ProfileRow {
    escape_id: String,
    escape_release: Uuid,
    escape_revision: i32,
    grapple_id: String,
    grapple_release: Uuid,
    grapple_revision: i32,
    condition_id: String,
    condition_release: Uuid,
    condition_pack: String,
    condition_version: String,
    condition_revision: i32,
    name: String,
}

impl ProfileRow {
    fn profile(self) -> Sources {
        Sources {
            name: self.name,
            origin: ClassicLink {
                grapple: entry_source(self.grapple_id, self.grapple_release, self.grapple_revision),
                escape: entry_source(self.escape_id, self.escape_release, self.escape_revision),
                condition_release: self.condition_release,
                condition: EntryRef {
                    pack_id: self.condition_pack,
                    pack_version: self.condition_version,
                    entry_id: self.condition_id,
                    revision: self.condition_revision,
                },
            },
        }
    }
}

async fn legacy_profile(tx: &mut Tx<'_>, context: &Context<'_>) -> Result<Option<Sources>> {
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT v.entry_id,v.release_id
         FROM grimoria.catalog_visible_entries($1,$2,true) v
         WHERE v.pack_id=$3 AND v.version=$4 AND v.revision=$5 AND v.edition='2014' AND v.family='phb'
           AND ((v.entry_id IN ($6,$7) AND v.kind='action' AND v.entry->'data'->>'economy'='action')
                OR (v.entry_id=$8 AND v.kind='condition'))
         ORDER BY v.entry_id",
    )
    .bind(context.campaign).bind(context.actor.account_id).bind(PACK).bind(VERSION)
    .bind(REVISION).bind(ESCAPE).bind(GRAPPLE).bind(CONDITION)
    .fetch_all(&mut **tx)
    .await?;
    match rows.as_slice() {
        [
            (escape, release),
            (grapple, grapple_release),
            (condition, condition_release),
        ] if escape == ESCAPE
            && grapple == GRAPPLE
            && condition == CONDITION
            && release == grapple_release
            && release == condition_release =>
        {
            Ok(Some(Sources {
                name: "Fuga dalla presa (2014)".to_owned(),
                origin: ClassicLink {
                    grapple: entry_source(grapple.clone(), *release, REVISION),
                    escape: entry_source(escape.clone(), *release, REVISION),
                    condition: condition_reference(),
                    condition_release: *release,
                },
            }))
        }
        _ => Ok(None),
    }
}

async fn resolved_source(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    escape: &Source,
) -> Result<ClassicLink> {
    sources(tx, context)
        .await?
        .into_iter()
        .map(|row| row.origin)
        .find(|row| row.escape == *escape)
        .ok_or_else(Problem::missing)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bind {
    participant_id: Uuid,
    holder_id: Uuid,
    effect_id: Uuid,
    source: Source,
    escape_source: Source,
    confirm: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Begin {
    participant_id: Uuid,
    effect_id: Uuid,
    source: Source,
    check: EscapeCheck,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolve {
    participant_id: Uuid,
    attempt_id: Uuid,
    target: Evidence,
    holder: Evidence,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Evidence {
    RequestedRoll { revision: i32 },
    PhysicalTotal { total: i32 },
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Requested {
    character: Uuid,
    account: Uuid,
    epoch: Uuid,
    roll: Uuid,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    id: Uuid,
    effect: Uuid,
    holder: Uuid,
    session: Uuid,
    frontier: i32,
    source: Source,
    check: EscapeCheck,
    target_roll: Option<Requested>,
    holder_roll: Option<Requested>,
}

impl EscapeCheck {
    fn stat(self) -> &'static str {
        match self {
            Self::Athletics => "skill.athletics",
            Self::Acrobatics => "skill.acrobatics",
        }
    }
}

fn attempt(member: &Value) -> Result<Option<Attempt>> {
    member
        .get(ATTEMPT)
        .map(|row| decode(row.clone()))
        .transpose()
}

fn clear(member: &mut Value) -> Result<()> {
    member
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove(ATTEMPT);
    Ok(())
}

fn target_mut(stored: &mut Stored, id: Uuid) -> Result<&mut Value> {
    stored
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(id))
        .ok_or_else(Problem::missing)
}

fn stale() -> Problem {
    Problem::conflict("Il tentativo di fuga è cambiato o non è più attivo.")
}

fn current_turn(stored: &Stored, participant: Uuid) -> bool {
    stored.enc.active_visit()
        && stored.is_acting(participant)
        && stored.enc.legendary_window.is_none()
}

async fn live_link(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    stored: &Stored,
    participant: Uuid,
    effect: Uuid,
    source: &ClassicLink,
) -> Result<Link> {
    let target = stored.enc.participant(participant)?;
    let link = links(target)?
        .into_iter()
        .find(|link| {
            link.effect_id == effect
                && link.encounter_id == context.encounter
                && link.classic_source.as_ref() == Some(source)
                && link.escape_dc.is_none()
        })
        .ok_or_else(Problem::missing)?;
    let holder = stored.enc.participant(link.holder_id)?;
    if !suppression::present(target)
        || target["dead"] == true
        || !can_hold(tx, context, holder).await?
        || !link.matches(&rules::creature_effects(tx, context, target).await?)
    {
        return Err(Problem::missing());
    }
    Ok(link)
}

pub(in crate::platform::combat) async fn bind(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    value: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Bind = decode(value)?;
    let context = stored.context(scope);
    options::require_module_tx(tx, scope.campaign, "compendium").await?;
    let origin = resolved_source(tx, &context, &input.escape_source).await?;
    if input.source != origin.grapple
        || input.participant_id == input.holder_id
        || !input.confirm
        || !stored.enc.active_visit()
        || stored.enc.legendary_window.is_some()
    {
        return Err(stale());
    }
    let target = stored.enc.participant(input.participant_id)?;
    let holder = stored.enc.participant(input.holder_id)?;
    let mut list = links(target)?;
    if target["dead"] == true
        || target["rowId"].is_null()
        || !suppression::present(target)
        || !can_hold(tx, &context, holder).await?
        || list.iter().any(|link| link.effect_id == input.effect_id)
        || !origin.matches(
            &rules::creature_effects(tx, &context, target).await?,
            input.effect_id,
        )
    {
        return Err(stale());
    }
    list.push(Link {
        encounter_id: context.encounter,
        effect_id: input.effect_id,
        holder_id: input.holder_id,
        attack_result_id: None,
        escape_dc: None,
        classic_source: Some(origin),
    });
    store(target_mut(stored, input.participant_id)?, list)?;
    Ok(
        json!({"effectId":input.effect_id,"holderId":input.holder_id,"source":input.source,"_dmDetails":true}),
    )
}

async fn request(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &Value,
    stat: &str,
) -> Result<Option<Requested>> {
    let Some(character) = uid(member, "characterId") else {
        return Ok(None);
    };
    let viewer = projection::viewers(tx, context.campaign)
        .await?
        .into_iter()
        .find(|viewer| {
            viewer.character == character
                && uid(member, "account") == Some(viewer.account)
                && uid(member, "epoch") == Some(viewer.epoch)
        })
        .ok_or_else(stale)?;
    let roll = narrative_rolls::request_grapple_check(
        tx,
        context.campaign,
        context.actor,
        character,
        stat,
    )
    .await?;
    Ok(Some(Requested {
        character,
        account: viewer.account,
        epoch: viewer.epoch,
        roll,
    }))
}

pub(in crate::platform::combat) async fn begin(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    value: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Begin = decode(value)?;
    let context = stored.context(scope);
    options::require_module_tx(tx, scope.campaign, "compendium").await?;
    let origin = resolved_source(tx, &context, &input.source).await?;
    let link = live_link(
        tx,
        &context,
        stored,
        input.participant_id,
        input.effect_id,
        &origin,
    )
    .await?;
    if !current_turn(stored, input.participant_id)
        || attempt(stored.enc.participant(input.participant_id)?)?.is_some()
    {
        return Err(stale());
    }
    let target = target_mut(stored, input.participant_id)?;
    rules::payment(
        tx,
        &context,
        target,
        "action",
        None,
        true,
        PaymentPurpose::Ability,
    )
    .await?;
    creature_actions::close_recharge(target, context.frontier)?;
    let target_roll = request(tx, &context, target, input.check.stat()).await?;
    let holder_roll = request(
        tx,
        &context,
        stored.enc.participant(link.holder_id)?,
        EscapeCheck::Athletics.stat(),
    )
    .await?;
    let attempt = Attempt {
        id: Uuid::new_v4(),
        effect: link.effect_id,
        holder: link.holder_id,
        session: context.session,
        frontier: context.frontier,
        source: input.source,
        check: input.check,
        target_roll,
        holder_roll,
    };
    target_mut(stored, input.participant_id)?[ATTEMPT] = json!(attempt);
    Ok(
        json!({"attemptId":attempt.id,"effectId":attempt.effect,"holderId":attempt.holder,"_dmDetails":true}),
    )
}

async fn observe(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    request: Requested,
    stat: &str,
    lock: bool,
) -> Result<Option<(String, i32, Option<i32>)>> {
    let query = "SELECT t.status,t.revision,t.total
        FROM grimoria.narrative_roll_targets t JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
        JOIN grimoria.characters c ON (c.campaign_id,c.id,c.account_id)=(t.campaign_id,t.character_id,t.account_id)
        JOIN grimoria.memberships m ON (m.campaign_id,m.account_id,m.joined_at)=(t.campaign_id,t.account_id,t.joined_at)
        JOIN grimoria.accounts a ON a.id=t.account_id
        WHERE (t.campaign_id,r.session_id,t.character_id,t.account_id,t.roll_id)=($1,$2,$3,$4,$5)
          AND r.kind='skill' AND r.stat=$6 AND m.role='player' AND m.revoked_at IS NULL
          AND NOT a.suspended AND c.status='active'";
    let query = if lock {
        format!("{query} FOR UPDATE OF t")
    } else {
        query.to_owned()
    };
    Ok(sqlx::query_as(&query)
        .bind(context.campaign)
        .bind(context.session)
        .bind(request.character)
        .bind(request.account)
        .bind(request.roll)
        .bind(stat)
        .fetch_optional(&mut **tx)
        .await?)
}

fn enrolled(member: &Value, request: Requested) -> bool {
    uid(member, "characterId") == Some(request.character)
        && uid(member, "account") == Some(request.account)
        && uid(member, "epoch") == Some(request.epoch)
}

async fn total(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    request: Option<Requested>,
    member: &Value,
    evidence: Evidence,
    stat: &str,
) -> Result<i32> {
    match (request, evidence) {
        (Some(request), Evidence::RequestedRoll { revision }) if enrolled(member, request) => {
            observe(tx, context, request, stat, true)
                .await?
                .filter(|(status, actual, _)| status == "answered" && *actual == revision)
                .and_then(|(_, _, total)| total)
                .ok_or_else(stale)
        }
        (None, Evidence::PhysicalTotal { total }) if uid(member, "characterId").is_none() => {
            Ok(total)
        }
        _ => Err(stale()),
    }
}

fn escaped(target: i32, holder: i32) -> bool {
    target > holder
}

pub(in crate::platform::combat) async fn resolve(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    value: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Resolve = decode(value)?;
    let context = stored.context(scope);
    options::require_module_tx(tx, scope.campaign, "compendium").await?;
    let target = stored.enc.participant(input.participant_id)?;
    let attempt = attempt(target)?.ok_or_else(stale)?;
    let origin = resolved_source(tx, &context, &attempt.source).await?;
    if attempt.id != input.attempt_id
        || attempt.session != context.session
        || attempt.frontier != context.frontier
        || !current_turn(stored, input.participant_id)
    {
        return Err(stale());
    }
    let link = live_link(
        tx,
        &context,
        stored,
        input.participant_id,
        attempt.effect,
        &origin,
    )
    .await?;
    if link.holder_id != attempt.holder {
        return Err(stale());
    }
    let holder = stored.enc.participant(attempt.holder)?;
    let target_total = total(
        tx,
        &context,
        attempt.target_roll,
        target,
        input.target,
        attempt.check.stat(),
    )
    .await?;
    let holder_total = total(
        tx,
        &context,
        attempt.holder_roll,
        holder,
        input.holder,
        EscapeCheck::Athletics.stat(),
    )
    .await?;
    let success = escaped(target_total, holder_total);
    let target = target_mut(stored, input.participant_id)?;
    if success && !end(tx, &context, target, attempt.effect).await? {
        return Err(stale());
    }
    clear(target)?;
    Ok(
        json!({"attemptId":attempt.id,"effectId":attempt.effect,"holderId":attempt.holder,
        "check":attempt.check,"targetTotal":target_total,"holderTotal":holder_total,
        "targetRollId":attempt.target_roll.map(|r| r.roll),"holderRollId":attempt.holder_roll.map(|r| r.roll),
        "success":success,"tie":target_total==holder_total,"_dmDetails":true}),
    )
}

async fn retire(tx: &mut Tx<'_>, context: &Context<'_>, attempt: Attempt) -> Result<()> {
    for request in [attempt.target_roll, attempt.holder_roll]
        .into_iter()
        .flatten()
    {
        narrative_rolls::retire_run_rolls(
            tx,
            context.campaign,
            request.account,
            request.character,
            &[request.roll],
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn retire_member(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &mut Value,
) -> Result<()> {
    if let Some(attempt) = attempt(member)? {
        retire(tx, context, attempt).await?;
        clear(member)?;
    }
    Ok(())
}

pub(super) async fn reconcile(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    stored: &mut Stored,
) -> Result<()> {
    for index in 0..stored.enc.participants.len() {
        let target = &stored.enc.participants[index];
        let Some(attempt) = attempt(target)? else {
            continue;
        };
        let target_id = required(target, "id")?;
        let profiles = sources(tx, context).await?;
        let source = profiles
            .iter()
            .find(|row| row.origin.escape == attempt.source)
            .map(|row| &row.origin);
        let link_live = links(target)?.iter().any(|link| {
            link.effect_id == attempt.effect
                && link.holder_id == attempt.holder
                && source.is_some()
                && link.classic_source.as_ref() == source
        });
        if !current_turn(stored, target_id)
            || attempt.session != context.session
            || attempt.frontier != context.frontier
            || !link_live
        {
            retire(tx, context, attempt).await?;
            clear(&mut stored.enc.participants[index])?;
        }
    }
    Ok(())
}

async fn status(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    request: Option<Requested>,
    stat: &str,
) -> Result<Value> {
    let Some(request) = request else {
        return Ok(json!({"kind":"physicalTotal"}));
    };
    let observed = observe(tx, context, request, stat, false).await?;
    Ok(match observed {
        Some((status, revision, _)) => {
            json!({"kind":"requestedRoll","rollId":request.roll,"status":status,"revision":revision})
        }
        None => json!({"kind":"requestedRoll","status":"unavailable"}),
    })
}

pub(in crate::platform::combat) async fn view(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &Value,
    effects: &Value,
    profiles: &[Sources],
) -> Result<Value> {
    if !effects.is_array() {
        return Ok(Value::Null);
    }
    let active = rules::creature_effects(tx, context, member).await?;
    let bound = links(member)?;
    let mut eligible = Vec::new();
    for effect in effects
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| uid(row, "id"))
    {
        if bound.iter().any(|link| link.effect_id == effect) {
            continue;
        }
        for profile in profiles {
            if profile.origin.matches(&active, effect) {
                eligible.push(json!({"effectId":effect,"escape":profile.origin.escape}));
            }
        }
    }
    let pending = match attempt(member)? {
        Some(row) => json!({"id":row.id,"effectId":row.effect,"check":row.check,
            "target":status(tx, context, row.target_roll, row.check.stat()).await?,
            "holder":status(tx, context, row.holder_roll, EscapeCheck::Athletics.stat()).await?}),
        None => Value::Null,
    };
    Ok(json!({"eligible":eligible,"attempt":pending}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_escape_requires_a_strict_win_for_either_check() {
        for check in [EscapeCheck::Athletics, EscapeCheck::Acrobatics] {
            assert!(matches!(
                check.stat(),
                "skill.athletics" | "skill.acrobatics"
            ));
            for (target, success) in [(17, false), (18, false), (19, true)] {
                assert_eq!(escaped(target, 18), success);
            }
        }
    }

    #[test]
    fn classic_link_requires_its_exact_printed_condition() {
        let id = Uuid::new_v4();
        let release_id = Uuid::new_v4();
        let origin = ClassicLink {
            grapple: entry_source(GRAPPLE.to_owned(), release_id, REVISION),
            escape: entry_source(ESCAPE.to_owned(), release_id, REVISION),
            condition_release: release_id,
            condition: condition_reference(),
        };
        let matching = json!({"id":id,"condition":"grappled","operational":true,
            "reference":condition_reference(),"sourceReleaseId":release_id});
        assert!(origin.matches(
            &game::effects::combat::Effects::read(Some(&json!([matching.clone()]))).unwrap(),
            id
        ));
        for (field, value) in [
            ("reference", Value::Null),
            (
                "reference",
                json!({"entryId":CONDITION,"packId":PACK,"packVersion":VERSION,"revision":12}),
            ),
            ("sourceReleaseId", json!(Uuid::new_v4())),
            ("condition", json!("restrained")),
            ("operational", json!(false)),
        ] {
            let mut effect = matching.clone();
            effect[field] = value;
            let stored = game::effects::combat::Effects::read(Some(&json!([effect]))).unwrap();
            assert!(!origin.matches(&stored, id), "{field}");
        }
    }

    #[test]
    fn fixed_dc_links_round_trip_without_contest_metadata() {
        let old = json!({"encounterId":Uuid::new_v4(),"effectId":Uuid::new_v4(),
            "holderId":Uuid::new_v4(),"attackResultId":Uuid::new_v4(),"escapeDc":18});
        let link: Link = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(link).unwrap(), old);
    }
}
