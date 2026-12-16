use super::{model::*, *};
use grimoria_compendium::encounter_scene::{MAX_CREATURES, QuantityDice};
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Disposition {
    Enemy,
    Ally,
    Neutral,
}

impl Disposition {
    fn kind(self) -> &'static str {
        match self {
            Self::Enemy => "enemy",
            Self::Ally => "ally",
            Self::Neutral => "neutral",
        }
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Branch {
    IntroduceCreature {
        stat_block: Target,
        quantity: Option<usize>,
        quantity_dice: Option<QuantityDice>,
        disposition: Option<Disposition>,
    },
    IntroduceCreatures {
        slots: BTreeMap<String, Slot>,
        disposition: Option<Disposition>,
    },
    IntroduceVehicle {
        vehicle: Target,
        disposition: Option<Disposition>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    target: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Slot {
    stat_block: Target,
    quantity: Option<usize>,
    quantity_dice: Option<QuantityDice>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    source: Reference,
    scene_id: String,
    branch_id: String,
    disposition: Option<Disposition>,
    #[serde(default, deserialize_with = "present")]
    quantity_total: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    quantity_totals: Option<BTreeMap<String, i32>>,
}

fn present<'de, D: serde::Deserializer<'de>, V: Deserialize<'de>>(
    input: D,
) -> std::result::Result<Option<V>, D::Error> {
    V::deserialize(input).map(Some)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SceneKey {
    source: Reference,
    scene_id: String,
    branch_id: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Origin {
    #[serde(flatten)]
    scene: SceneKey,
    provider: Reference,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slot_id: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChoiceOrigin {
    #[serde(flatten)]
    scene: SceneKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<Reference>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Choice {
    origin: ChoiceOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_pack_key: Option<Uuid>,
    account_id: Uuid,
    command_id: Uuid,
    disposition: Disposition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quantity_roll: Option<QuantityRoll>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    slots: Vec<SlotChoice>,
    participant_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    vehicle_ids: Vec<Uuid>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuantityRoll {
    dice: QuantityDice,
    total: i32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SlotChoice {
    id: String,
    provider: Reference,
    participant_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quantity_roll: Option<QuantityRoll>,
}

enum Quantity {
    Fixed(usize),
    Dice(QuantityDice, RangeInclusive<i32>),
}

impl Quantity {
    fn declared(fixed: Option<usize>, dice: Option<QuantityDice>) -> Result<Self> {
        match (fixed, dice) {
            (None, Some(dice)) => Ok(Self::Dice(
                dice,
                dice.bounds().ok_or_else(Problem::missing)?,
            )),
            (None, None) => Ok(Self::Fixed(1)),
            (Some(fixed), None) if (1..=MAX_CREATURES as usize).contains(&fixed) => {
                Ok(Self::Fixed(fixed))
            }
            _ => Err(Problem::missing()),
        }
    }

    fn maximum(&self) -> usize {
        match self {
            Self::Fixed(fixed) => *fixed,
            Self::Dice(_, limits) => *limits.end() as usize,
        }
    }

    fn resolve(self, total: Option<i32>) -> Result<(usize, Option<QuantityRoll>)> {
        match (self, total) {
            (Self::Fixed(quantity), None) => Ok((quantity, None)),
            (Self::Fixed(_), Some(_)) => Err(Problem::bad("La quantità è stabilita dalla scena.")),
            (Self::Dice(dice, bounds), Some(total)) if bounds.contains(&total) => {
                let quantity = usize::try_from(total).map_err(|_| Problem::internal())?;
                Ok((quantity, Some(QuantityRoll { dice, total })))
            }
            (Self::Dice(_, bounds), _) => Err(Problem::bad(&format!(
                "Attesta un totale fisico da {} a {} per questo ramo.",
                bounds.start(),
                bounds.end()
            ))),
        }
    }

    fn project(self, branch: &mut Value) {
        match self {
            Self::Fixed(quantity) => branch["quantity"] = json!(quantity),
            Self::Dice(dice, bounds) => {
                branch["quantityDice"] = json!(dice);
                branch["quantityRange"] = json!({"min":bounds.start(),"max":bounds.end()});
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Provider {
    slot_id: Option<String>,
    reference: Reference,
    data: Option<Value>,
    name: Option<String>,
}

struct Member<'a> {
    provider: &'a Provider,
    quantity: Quantity,
}

struct ConfirmedMember<'a> {
    quantity: usize,
    roll: Option<QuantityRoll>,
    name: &'a str,
    data: &'a Value,
    provider: &'a Reference,
}

impl<'a> Member<'a> {
    fn confirm(self, total: Option<i32>) -> Result<ConfirmedMember<'a>> {
        let (quantity, roll) = self.quantity.resolve(total)?;
        Ok(ConfirmedMember {
            quantity,
            roll,
            name: self.provider.name.as_deref().ok_or_else(Problem::missing)?,
            data: self.provider.data.as_ref().ok_or_else(Problem::missing)?,
            provider: &self.provider.reference,
        })
    }
}

enum Introduction<'a> {
    Creature(Member<'a>),
    Creatures(BTreeMap<&'a str, Member<'a>>),
    Vehicle(&'a Provider),
}

impl Introduction<'_> {
    fn project(self, branch: &mut Value) {
        match self {
            Self::Creature(member) => member.quantity.project(branch),
            Self::Vehicle(_) => {
                branch["kind"] = json!("introduceVehicle");
                branch["quantity"] = json!(1);
            }
            Self::Creatures(members) => {
                let mut slots = serde_json::Map::new();
                for (id, member) in members {
                    let mut quantity = json!({});
                    member.quantity.project(&mut quantity);
                    slots.insert(id.to_owned(), quantity);
                }
                branch["kind"] = json!("introduceCreatures");
                branch["slots"] = Value::Object(slots);
            }
        }
    }
}

#[derive(sqlx::FromRow)]
struct Opportunity {
    source_pack_key: Uuid,
    scene_id: String,
    branch_id: String,
    definition: DbJson<Branch>,
    providers: DbJson<Vec<Provider>>,
}

impl Opportunity {
    fn provider(&self, slot: Option<&str>, target: &Target) -> Result<&Provider> {
        self.providers
            .0
            .iter()
            .find(|row| row.slot_id.as_deref() == slot && target.target == row.reference.entry_id)
            .ok_or_else(Problem::missing)
    }

    fn recipe(&self) -> Result<(Introduction<'_>, Option<Disposition>)> {
        let recipe = match &self.definition.0 {
            Branch::IntroduceCreature {
                stat_block,
                quantity,
                quantity_dice,
                disposition,
            } if self.providers.0.len() == 1 => (
                Introduction::Creature(Member {
                    provider: self.provider(None, stat_block)?,
                    quantity: Quantity::declared(*quantity, *quantity_dice)?,
                }),
                *disposition,
            ),
            Branch::IntroduceCreatures { slots, disposition }
                if slots.len() == self.providers.0.len()
                    && (2..=MAX_CREATURES as usize).contains(&slots.len()) =>
            {
                let mut members = BTreeMap::new();
                let mut maximum = 0_usize;
                for (id, slot) in slots {
                    let quantity = Quantity::declared(slot.quantity, slot.quantity_dice)?;
                    maximum = maximum
                        .checked_add(quantity.maximum())
                        .filter(|total| *total <= MAX_CREATURES as usize)
                        .ok_or_else(Problem::missing)?;
                    members.insert(
                        id.as_str(),
                        Member {
                            provider: self.provider(Some(id), &slot.stat_block)?,
                            quantity,
                        },
                    );
                }
                (Introduction::Creatures(members), *disposition)
            }
            Branch::IntroduceVehicle {
                vehicle,
                disposition,
            } if self.providers.0.len() == 1 => (
                Introduction::Vehicle(self.provider(None, vehicle)?),
                *disposition,
            ),
            _ => return Err(Problem::missing()),
        };
        Ok(recipe)
    }
}

async fn consumed_scenes<'a>(
    tx: &mut Tx<'_>,
    enc: &'a Encounter,
    source: &Reference,
    pack_key: Uuid,
) -> Result<BTreeSet<&'a str>> {
    let relevant = enc
        .scene_choices
        .iter()
        .filter(|choice| choice.origin.scene.source.entry_id == source.entry_id);
    let legacy: Vec<_> = relevant
        .clone()
        .filter(|choice| choice.source_pack_key.is_none())
        .map(|choice| choice.origin.scene.source.release_id)
        .collect();
    let legacy: Vec<Uuid> = if legacy.is_empty() {
        Vec::new()
    } else {
        // Earlier encounter states carried the release pin alone.
        sqlx::query_scalar(
            "SELECT id FROM grimoria.catalog_releases WHERE id=ANY($1) AND pack_key=$2",
        )
        .bind(legacy)
        .bind(pack_key)
        .fetch_all(&mut **tx)
        .await?
    };
    Ok(relevant
        .filter(|choice| {
            choice.source_pack_key == Some(pack_key)
                || choice.source_pack_key.is_none()
                    && legacy.contains(&choice.origin.scene.source.release_id)
        })
        .map(|choice| choice.origin.scene.scene_id.as_str())
        .collect())
}

async fn options_for(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    source: &Reference,
    exact_branch: Option<(&str, &str)>,
    load_block: bool,
) -> Result<Vec<Opportunity>> {
    if !scope.actor.is_dm {
        return Err(Problem::missing());
    }
    options::require_module_tx(tx, scope.campaign, "compendium").await?;
    let (scene, branch) = exact_branch
        .map(|(scene, branch)| (Some(scene), Some(branch)))
        .unwrap_or_default();
    Ok(sqlx::query_as(include_str!("scene_branches.sql"))
        .bind(scope.campaign)
        .bind(scope.actor.account_id)
        .bind(source.release_id)
        .bind(&source.entry_id)
        .bind(source.revision)
        .bind(scene)
        .bind(branch)
        .bind(load_block)
        .fetch_all(&mut **tx)
        .await?)
}

async fn exact(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    source: &Reference,
    scene: &str,
    branch: &str,
    load_block: bool,
) -> Result<Opportunity> {
    let choices = options_for(tx, scope, source, Some((scene, branch)), load_block).await?;
    let [choice]: [Opportunity; 1] = choices.try_into().map_err(|_| Problem::missing())?;
    Ok(choice)
}

pub(super) async fn list(
    State(db): State<PgPool>,
    Path((campaign, encounter)): Path<(Uuid, Uuid)>,
    Query(source): Query<Reference>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    list_for(&db, &headers, campaign, Some(encounter), source).await
}

pub(super) async fn list_current(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    Query(source): Query<Reference>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    list_for(&db, &headers, campaign, None, source).await
}

async fn list_for(
    db: &PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
    encounter: Option<Uuid>,
    source: Reference,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin_mechanics(db, headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::missing());
    }
    let active = read_stored(&mut tx, campaign, encounter, false)
        .await?
        .filter(|stored| stored.enc.phase != Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    if game::live_session(&mut tx, campaign).await? != Some(active.session) {
        return Err(Problem::missing());
    }
    let scope = Scope {
        campaign,
        actor: &actor,
        cmd: None,
    };
    let mut branches = Vec::new();
    let available = options_for(&mut tx, &scope, &source, None, false).await?;
    if let Some(first) = available.first() {
        let consumed =
            consumed_scenes(&mut tx, &active.enc, &source, first.source_pack_key).await?;
        for row in available {
            if consumed.contains(row.scene_id.as_str()) {
                continue;
            }
            let (introduction, disposition) = row.recipe()?;
            let mut branch = json!({"sceneId":row.scene_id,"branchId":row.branch_id,
                                    "disposition":disposition});
            introduction.project(&mut branch);
            branches.push(branch);
        }
    }
    tx.commit().await?;
    Ok(Json(
        json!({"source":source,"encounterId":active.enc.id,"revision":active.revision,"branches":branches}),
    ))
}

pub(super) async fn choose(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    encounter: &mut Encounter,
    payload: Value,
) -> Result<Value> {
    let Input {
        source,
        scene_id,
        branch_id,
        disposition,
        quantity_total,
        quantity_totals,
    } = decode(payload)?;
    let command_id = scope.cmd.ok_or_else(Problem::internal)?;
    let opportunity = exact(tx, scope, &source, &scene_id, &branch_id, true).await?;
    if consumed_scenes(tx, encounter, &source, opportunity.source_pack_key)
        .await?
        .contains(scene_id.as_str())
    {
        return Err(Problem::conflict(
            "È già stato scelto il ramo di questa scena.",
        ));
    }
    let (introduction, declared_disposition) = opportunity.recipe()?;
    let disposition = match (declared_disposition, disposition) {
        (Some(fixed), Some(selected)) if fixed != selected => {
            return Err(Problem::bad("La disposizione è stabilita dalla scena."));
        }
        (declared, selected) => declared
            .or(selected)
            .ok_or_else(|| Problem::bad("Indica la disposizione nella scena."))?,
    };
    let scene = SceneKey {
        source,
        scene_id,
        branch_id,
    };
    let mut choice = Choice {
        origin: ChoiceOrigin {
            scene: scene.clone(),
            provider: None,
        },
        source_pack_key: Some(opportunity.source_pack_key),
        account_id: scope.actor.account_id,
        command_id,
        disposition,
        quantity_roll: None,
        slots: Vec::new(),
        participant_ids: Vec::new(),
        vehicle_ids: Vec::new(),
    };
    match introduction {
        Introduction::Creature(member) => {
            if quantity_totals.is_some() {
                return Err(Problem::bad("Questo ramo usa una sola quantità."));
            }
            let member = member.confirm(quantity_total)?;
            let origin = Origin {
                scene,
                provider: member.provider.clone(),
                slot_id: None,
            };
            choice.origin.provider = Some(origin.provider.clone());
            choice.participant_ids =
                add_creatures(tx, scope, encounter, disposition, origin, &member).await?;
            choice.quantity_roll = member.roll;
        }
        Introduction::Vehicle(provider) => {
            if quantity_total.is_some() || quantity_totals.is_some() {
                return Err(Problem::bad("La quantità è stabilita dalla scena."));
            }
            let origin = Origin {
                scene,
                provider: provider.reference.clone(),
                slot_id: None,
            };
            choice.origin.provider = Some(origin.provider.clone());
            choice.vehicle_ids.push(vehicles::introduce(
                encounter,
                provider.name.clone().ok_or_else(Problem::missing)?,
                origin,
                disposition.kind(),
                provider.data.clone().ok_or_else(Problem::missing)?,
            )?);
        }
        Introduction::Creatures(members) => {
            if quantity_total.is_some() {
                return Err(Problem::bad("Attesta separatamente i totali dei gruppi."));
            }
            let mut quantity_totals = quantity_totals.unwrap_or_default();
            let mut plan = Vec::new();
            let mut total = 0_usize;
            for (id, member) in members {
                let member = member.confirm(quantity_totals.remove(id))?;
                total = total
                    .checked_add(member.quantity)
                    .ok_or_else(|| Problem::bad("Troppi partecipanti per questo ramo."))?;
                plan.push((id, member));
            }
            if !quantity_totals.is_empty() {
                return Err(Problem::bad("Totale attestato per un gruppo sconosciuto."));
            }
            library::ensure_capacity(encounter, total)?;
            let mut name_counts = BTreeMap::<_, usize>::new();
            for (_, member) in &plan {
                *name_counts.entry(member.name).or_default() += member.quantity;
            }
            let mut used_names: BTreeSet<String> = name_counts
                .iter()
                .filter(|(_, count)| **count == 1)
                .map(|(name, _)| (*name).to_owned())
                .collect();
            let mut name_indices = BTreeMap::<_, usize>::new();
            let mut names = BTreeMap::new();
            for (id, member) in plan {
                let origin = Origin {
                    scene: scene.clone(),
                    provider: member.provider.clone(),
                    slot_id: Some(id.to_owned()),
                };
                let participant_ids =
                    add_creatures(tx, scope, encounter, disposition, origin, &member).await?;
                if name_counts[member.name] > 1 {
                    let index = name_indices.entry(member.name).or_default();
                    for participant in &participant_ids {
                        loop {
                            *index += 1;
                            let name = format!("{} {index}", member.name);
                            if used_names.insert(name.clone()) {
                                names.insert(*participant, name);
                                break;
                            }
                        }
                    }
                }
                choice
                    .participant_ids
                    .extend(participant_ids.iter().copied());
                choice.slots.push(SlotChoice {
                    id: id.to_owned(),
                    provider: member.provider.clone(),
                    participant_ids,
                    quantity_roll: member.roll,
                });
            }
            // Scene creatures use independent initiative rows in this encounter.
            for participant in &mut encounter.participants {
                if let Some(name) = uid(participant, "id").and_then(|id| names.get(&id)) {
                    participant["name"] = json!(name);
                }
            }
            for row in &mut encounter.rows {
                if let [member] = row.members.as_slice()
                    && let Some(name) = names.get(member)
                {
                    row.name.clone_from(name);
                }
            }
        }
    }
    let recorded = json!(choice);
    encounter.scene_choices.push(choice);
    Ok(json!({"sceneChoice":recorded}))
}

async fn add_creatures(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    encounter: &mut Encounter,
    disposition: Disposition,
    origin: Origin,
    member: &ConfirmedMember<'_>,
) -> Result<Vec<Uuid>> {
    let seed = Seed {
        name: member.name.to_owned(),
        kind: disposition.kind().into(),
        quantity: member.quantity,
        max_hp: None,
        armor_class: None,
        speed_feet: None,
        group: None,
        controller: None,
        creator_binding: None,
        shared_turn: false,
        reference: Some(origin.provider.clone()),
        visibility: Visibility::default(),
        notes: String::new(),
        creature_progression: None,
    };
    let before = encounter.participants.len();
    library::add_creatures_with_provider(
        tx,
        scope.campaign,
        scope.actor,
        encounter,
        vec![seed],
        None,
        Some(member.data.clone()),
    )
    .await?;
    let origin = json!(origin);
    encounter.participants[before..]
        .iter_mut()
        .map(|participant| {
            participant["sceneOrigin"] = origin.clone();
            required(participant, "id")
        })
        .collect()
}

pub(super) async fn authorize_return(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    participant: &Value,
) -> Result<()> {
    let Some(origin) = participant.get("sceneOrigin") else {
        return Ok(());
    };
    let origin: Origin = decode(origin.clone())?;
    let provider: Reference = decode(participant["reference"].clone())?;
    if origin.provider != provider {
        return Err(Problem::missing());
    }
    authorize_origin(tx, scope, &origin, false).await
}

pub(super) async fn authorize_vehicle(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    origin: &Origin,
) -> Result<()> {
    authorize_origin(tx, scope, origin, true).await
}

async fn authorize_origin(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    origin: &Origin,
    vehicle: bool,
) -> Result<()> {
    let current = exact(
        tx,
        scope,
        &origin.scene.source,
        &origin.scene.scene_id,
        &origin.scene.branch_id,
        false,
    )
    .await?;
    let (introduction, _) = current.recipe()?;
    let provider = match (introduction, vehicle, origin.slot_id.as_deref()) {
        (Introduction::Vehicle(provider), true, None) => Some(provider),
        (Introduction::Creature(member), false, None) => Some(member.provider),
        (Introduction::Creatures(members), false, Some(id)) => {
            members.get(id).map(|member| member.provider)
        }
        _ => None,
    };
    if !provider.is_some_and(|provider| provider.reference == origin.provider) {
        return Err(Problem::missing());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_single_creature_and_vehicle_scene_origins_keep_their_shape() {
        let id = Uuid::nil();
        let source = json!({"releaseId":id,"entryId":"lore.paper-yard.notes","revision":1});
        for (branch, provider) in [
            ("creature", "creature.paper-yard.guard"),
            ("vehicle", "vehicle.paper-yard.ferry"),
        ] {
            let saved = json!({
                "source":source,"sceneId":"paper-yard","branchId":branch,
                "provider":{"releaseId":id,"entryId":provider,"revision":1},
            });
            let origin: Origin = serde_json::from_value(saved.clone()).unwrap();
            assert!(origin.slot_id.is_none());
            assert_eq!(json!(origin), saved);

            let mut choice = json!({"origin":saved,"accountId":id,"commandId":id,
                                    "disposition":"neutral","participantIds":[]});
            if branch == "creature" {
                choice["participantIds"] = json!([id]);
            } else {
                choice["vehicleIds"] = json!([id]);
            }
            let saved_choice: Choice = serde_json::from_value(choice.clone()).unwrap();
            assert!(saved_choice.slots.is_empty());
            assert_eq!(json!(saved_choice), choice);
        }
    }
}
