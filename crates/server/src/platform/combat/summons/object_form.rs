use super::*;
use crate::platform::game::effects::suppression::Origin;
use crate::platform::game::transformation::reselection::Size;
use grimoria_compendium::summons::ConcentrationEnd;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Profile {
    initiative: Initiative,
    #[serde(default)]
    ends_at_zero: bool,
    #[serde(default = "maximum_challenge")]
    pub maximum_challenge: f64,
}

fn maximum_challenge() -> f64 {
    9.0
}

impl Profile {
    pub(in crate::platform) fn read(value: &Value) -> Option<Self> {
        let profile: Self = serde_json::from_value(value.clone()).ok()?;
        (profile.initiative != Initiative::Independent
            && (0.0..=30.0).contains(&profile.maximum_challenge))
        .then_some(profile)
    }
}

pub(in crate::platform) struct Form<'a> {
    pub campaign: Uuid,
    pub caster: Uuid,
    pub cast: Uuid,
    pub source: &'a EntryRef,
    pub release: Uuid,
    pub concentration: Uuid,
    pub encounter: Uuid,
    pub session: Uuid,
    pub expected_revision: i32,
    pub item: Uuid,
    pub item_revision: i32,
    pub size: Size,
    pub profile: Profile,
    pub appearance: &'a EntryRef,
    pub range_feet: u32,
    pub distance_feet: u32,
    pub command: Uuid,
    pub origin: Origin,
}

pub(in crate::platform) async fn materialize(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    form: Form<'_>,
) -> Result<Value> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let mut stored = load(tx, form.campaign, Some(form.encounter), true)
        .await?
        .filter(|value| value.session == form.session && value.enc.phase != Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    check_revision(stored.revision, form.expected_revision)?;
    if form.distance_feet > form.range_feet || stored.enc.participants.len() >= 150 {
        return Err(unavailable());
    }
    let scope = Scope {
        campaign: form.campaign,
        actor,
        cmd: Some(form.command),
    };
    let caster_index = participant_index(tx, &scope, &stored, form.caster).await?;
    let caster = required(&stored.enc.participants[caster_index], "id")?;
    let owner_row = required(&stored.enc.participants[caster_index], "rowId")?;
    let (reference, name) = target(tx, &scope, form.appearance).await?;
    let block: Value = sqlx::query_scalar(
        "SELECT entry#>'{data,statBlock}' FROM grimoria.catalog_entries
         WHERE (release_id,entry_id,revision)=($1,$2,$3) AND kind='creature'",
    )
    .bind(reference.release_id)
    .bind(&reference.entry_id)
    .bind(reference.revision)
    .fetch_one(&mut **tx)
    .await?;
    if !form.size.allows(&block)
        || !block["challenge"]
            .as_f64()
            .is_some_and(|challenge| (0.0..=form.profile.maximum_challenge).contains(&challenge))
    {
        return Err(Problem::conflict(
            "La forma supera la taglia attestata o il grado di sfida consentito dal lancio.",
        ));
    }
    let ground =
        inventory::object_form::select(tx, form.campaign, form.item, form.item_revision).await?;
    let previous = stored.clone();
    let shared_turn = form.profile.initiative == Initiative::WithController;
    library::add_creatures_with_provider(
        tx,
        form.campaign,
        actor,
        &mut stored.enc,
        vec![Seed {
            name,
            kind: "summon".into(),
            quantity: 1,
            max_hp: None,
            armor_class: None,
            speed_feet: None,
            group: None,
            controller: Some(form.caster),
            creator_binding: None,
            shared_turn,
            reference: Some(reference),
            visibility: Visibility::default(),
            notes: String::new(),
            creature_progression: None,
        }],
        None,
        Some(block),
    )
    .await?;
    let member = stored
        .enc
        .participants
        .last_mut()
        .ok_or_else(Problem::internal)?;
    let participant = required(member, "id")?;
    member["summonId"] = json!(participant);
    member["summoner"] = json!(form.caster);
    member["summonPlacement"] = json!(ground.context);
    if form.profile.initiative == Initiative::AfterController {
        member["initiativeFollows"] = json!(owner_row);
    }
    member["transformedObject"] = json!(form.item);
    member["objectFormOrigin"] = json!(form.origin);
    order_followers(&mut stored.enc);
    let profile = Definition {
        version: 1,
        stat_block: Some(form.appearance.clone()),
        variants: Vec::new(),
        initiative: form.profile.initiative,
        max_active: None,
        recast: None,
        range_feet: form.range_feet,
        requires_visible_space: false,
        shares_resistance: false,
        ends_at_zero: form.profile.ends_at_zero,
        ends_on_death: true,
        persists_between_encounters: true,
        duration_minutes: None,
        duration_anchor: None,
        dismiss_action: None,
        concentration_end: Some(ConcentrationEnd::Dismiss),
        item_activation: None,
        variations: Default::default(),
    };
    let placement = Placement {
        position: ground.context,
        // The cast already attested the target object. No separate placement was selected.
        visible_to_caster: None,
        distance_feet: form.distance_feet,
        unoccupied: true,
    };
    let linked = sqlx::query(
        "INSERT INTO grimoria.combat_summons(id,campaign_id,encounter_id,creator_id,cast_id,
             transformed_item_id,concentration_id,source_release_id,source_entry_id,source_revision,profile,placement)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
         ON CONFLICT DO NOTHING",
    ).bind(participant).bind(form.campaign).bind(form.encounter).bind(form.caster).bind(form.cast)
        .bind(form.item).bind(form.concentration).bind(form.release).bind(&form.source.entry_id).bind(form.source.revision)
        .bind(DbJson(profile)).bind(DbJson(placement)).execute(&mut **tx).await?;
    if linked.rows_affected() != 1 {
        return Err(unavailable());
    }
    if shared_turn {
        super::super::turns::join_current(tx, &scope, &mut stored, caster, participant).await?;
    }
    stored.persist(tx).await?;
    inventory::object_form::notify_deposit(tx, form.campaign, ground.deposit).await?;
    scope
        .log(
            tx,
            &stored,
            "combat.object_transformed",
            json!({"participantId":participant,"objectId":form.item}),
        )
        .await?;
    projection::notify(tx, form.campaign, Some(&previous), Some(&stored)).await?;
    Ok(
        json!({"participantId":participant,"objectId":form.item,"encounterId":form.encounter,"revision":stored.revision}),
    )
}

pub(in crate::platform) async fn stabilize(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    concentration: Uuid,
) -> Result<Vec<Uuid>> {
    let before = load(tx, campaign, None, false).await?;
    let changed: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "WITH forms AS (
            SELECT id,profile->>'initiative'='withController' AS shared_turn
            FROM grimoria.combat_summons
            WHERE campaign_id=$1 AND concentration_id=$2 AND transformed_item_id IS NOT NULL
              AND ended_at IS NULL
         )
         UPDATE grimoria.combat_summons s SET concentration_id=NULL,control_lost=true,
             profile=jsonb_set(s.profile,'{initiative}','\"independent\"'::jsonb)
         FROM forms WHERE s.id=forms.id RETURNING s.id,s.encounter_id,forms.shared_turn",
    )
    .bind(campaign)
    .bind(concentration)
    .fetch_all(&mut **tx)
    .await?;
    if let Some(mut stored) = before
        && let Some(&(participant, _, shared_turn)) = changed
            .iter()
            .find(|(_, encounter, _)| *encounter == stored.enc.id)
    {
        let previous = stored.clone();
        if shared_turn {
            separate_turn(&mut stored.enc, participant)?;
        }
        super::reconcile(tx, campaign, &mut stored).await?;
        stored.persist(tx).await?;
        projection::notify(tx, campaign, Some(&previous), Some(&stored)).await?;
    }
    Ok(changed
        .into_iter()
        .map(|(participant, _, _)| participant)
        .collect())
}

fn separate_turn(enc: &mut Encounter, participant: Uuid) -> Result<()> {
    let member = enc
        .participants
        .iter_mut()
        .find(|member| uid(member, "id") == Some(participant))
        .ok_or_else(Problem::missing)?;
    let shared = required(member, "rowId")?;
    let name = member["name"]
        .as_str()
        .ok_or_else(Problem::internal)?
        .to_owned();
    let index = enc
        .rows
        .iter()
        .position(|row| row.id == shared)
        .ok_or_else(Problem::internal)?;
    let row = &mut enc.rows[index];
    if row.members.as_slice() == [participant] {
        row.name = name;
        return Ok(());
    }
    row.members.retain(|id| *id != participant);
    let total = row.total;
    let independent = Uuid::new_v4();
    member["rowId"] = json!(independent);
    // Keep the current visit and its end boundary. A detached row cannot take a second turn.
    if enc.acted.contains(&shared) {
        enc.acted.insert(independent);
    }
    enc.rows.insert(
        index + 1,
        Row {
            id: independent,
            name,
            total,
            members: vec![participant],
        },
    );
    order_followers(enc);
    Ok(())
}
