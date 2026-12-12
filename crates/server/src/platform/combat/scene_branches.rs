use super::{model::*, *};
use grimoria_compendium::encounter_scene::QuantityDice;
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
struct Input {
    source: Reference,
    scene_id: String,
    branch_id: String,
    disposition: Option<Disposition>,
    #[serde(default, deserialize_with = "present_total")]
    quantity_total: Option<i32>,
}

fn present_total<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<i32>, D::Error> {
    i32::deserialize(input).map(Some)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Origin {
    source: Reference,
    scene_id: String,
    branch_id: String,
    provider: Reference,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Choice {
    origin: Origin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_pack_key: Option<Uuid>,
    account_id: Uuid,
    command_id: Uuid,
    disposition: Disposition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quantity_roll: Option<QuantityRoll>,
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

enum Quantity {
    Fixed(usize),
    Dice(QuantityDice, RangeInclusive<i32>),
}

impl Quantity {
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

#[derive(sqlx::FromRow)]
struct Opportunity {
    source_pack_key: Uuid,
    scene_id: String,
    branch_id: String,
    definition: DbJson<Branch>,
    release_id: Uuid,
    entry_id: String,
    revision: i32,
    provider_data: Option<DbJson<Value>>,
    name: Option<String>,
}

impl Opportunity {
    fn recipe(&self) -> Result<(Quantity, Option<Disposition>)> {
        let (target, quantity, disposition) = match &self.definition.0 {
            Branch::IntroduceCreature {
                stat_block,
                quantity,
                quantity_dice,
                disposition,
            } => {
                let quantity = match (quantity, quantity_dice) {
                    (None, Some(dice)) => {
                        Quantity::Dice(*dice, dice.bounds().ok_or_else(Problem::missing)?)
                    }
                    (None, None) => Quantity::Fixed(1),
                    (Some(fixed), None) if (1..=100).contains(fixed) => Quantity::Fixed(*fixed),
                    _ => return Err(Problem::missing()),
                };
                (stat_block, quantity, *disposition)
            }
            Branch::IntroduceVehicle {
                vehicle,
                disposition,
            } => (vehicle, Quantity::Fixed(1), *disposition),
        };
        if target.target != self.entry_id {
            return Err(Problem::missing());
        }
        Ok((quantity, disposition))
    }

    fn is_vehicle(&self) -> bool {
        matches!(&self.definition.0, Branch::IntroduceVehicle { .. })
    }

    fn reference(&self) -> Reference {
        Reference {
            release_id: self.release_id,
            entry_id: self.entry_id.clone(),
            revision: self.revision,
        }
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
        .filter(|choice| choice.origin.source.entry_id == source.entry_id);
    let legacy: Vec<_> = relevant
        .clone()
        .filter(|choice| choice.source_pack_key.is_none())
        .map(|choice| choice.origin.source.release_id)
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
                    && legacy.contains(&choice.origin.source.release_id)
        })
        .map(|choice| choice.origin.scene_id.as_str())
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
            let (quantity, disposition) = row.recipe()?;
            let mut branch = json!({"sceneId":row.scene_id,"branchId":row.branch_id,
                                    "disposition":disposition});
            quantity.project(&mut branch);
            if row.is_vehicle() {
                branch["kind"] = json!("introduceVehicle");
            }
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
    let (quantity, declared_disposition) = opportunity.recipe()?;
    let (quantity, quantity_roll) = quantity.resolve(quantity_total)?;
    let disposition = match (declared_disposition, disposition) {
        (Some(fixed), Some(selected)) if fixed != selected => {
            return Err(Problem::bad("La disposizione è stabilita dalla scena."));
        }
        (declared, selected) => declared
            .or(selected)
            .ok_or_else(|| Problem::bad("Indica la disposizione nella scena."))?,
    };
    let origin = Origin {
        source,
        scene_id,
        branch_id,
        provider: opportunity.reference(),
    };
    let is_vehicle = opportunity.is_vehicle();
    let name = opportunity.name.ok_or_else(Problem::missing)?;
    let data = opportunity.provider_data.ok_or_else(Problem::missing)?.0;
    let mut participant_ids = Vec::new();
    let mut vehicle_ids = Vec::new();
    if is_vehicle {
        vehicle_ids.push(vehicles::introduce(
            encounter,
            name,
            origin.clone(),
            disposition.kind(),
            data,
        )?);
    } else {
        let seed = Seed {
            name,
            kind: disposition.kind().into(),
            quantity,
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
            Some(data),
        )
        .await?;
        for participant in &mut encounter.participants[before..] {
            participant_ids.push(required(participant, "id")?);
            participant["sceneOrigin"] = json!(origin);
        }
    }
    let choice = Choice {
        origin,
        source_pack_key: Some(opportunity.source_pack_key),
        account_id: scope.actor.account_id,
        command_id,
        disposition,
        quantity_roll,
        participant_ids,
        vehicle_ids,
    };
    let recorded = json!(choice);
    encounter.scene_choices.push(choice);
    Ok(json!({"sceneChoice":recorded}))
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
        &origin.source,
        &origin.scene_id,
        &origin.branch_id,
        false,
    )
    .await?;
    if current.is_vehicle() != vehicle || current.reference() != origin.provider {
        return Err(Problem::missing());
    }
    Ok(())
}
