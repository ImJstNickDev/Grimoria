//! A curse stays on the character who acquired it through attunement.

use grimoria_compendium::rules::{ItemCurse, RemoveItemCurses};

use super::*;
use crate::platform::{
    equipment_errata::EquipmentRule,
    game::inventory::{Item, Sheet},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Source {
    item_id: Uuid,
    definition: ItemCurse,
}

pub(in crate::platform) fn can_attest(sheet: &Sheet, item: &Item) -> Result<bool> {
    if item.quantity != 1 || item.runtime["attuned"] != true || definition(item)?.is_none() {
        return Ok(false);
    }
    Ok(!decode_effects(sheet.state.get("effects"))?
        .into_iter()
        .any(|effect| {
            effect
                .item_curse
                .is_some_and(|curse| curse.item_id == item.id)
        }))
}

fn definition(item: &Item) -> Result<Option<ItemCurse>> {
    if let Some(raw) = item.definition.pointer("/mechanics/data/itemCurse") {
        return serde_json::from_value(raw.clone())
            .map(Some)
            .map_err(|_| Problem::internal());
    }
    Ok(
        (EquipmentRule::for_item(&item.definition) == Some(EquipmentRule::MissileAttractionShield))
            .then_some(ItemCurse {
                version: 1,
                ranged_weapon_attraction: Some(10),
                vulnerabilities: Vec::new(),
            }),
    )
}

pub(in crate::platform) async fn attach_on_attunement(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &mut Sheet,
    item: &Item,
) -> Result<Option<Uuid>> {
    let Some(definition) = definition(item)? else {
        return Ok(None);
    };
    let reference = serde_json::from_value(item.definition["reference"].clone())
        .map_err(|_| Problem::internal())?;
    let release = serde_json::from_value(item.definition["mechanics"]["releaseId"].clone())
        .map_err(|_| Problem::internal())?;
    let actual_base = item.definition["mechanics"]["data"]["base"]["target"]
        .as_str()
        .unwrap_or_default();
    if !definition.valid_for(actual_base)
        || item.definition["mechanics"]["data"]["attunement"] != true
    {
        return Err(Problem::conflict(
            "La fonte della maledizione non è qualificata.",
        ));
    }
    let mut effects = decode_effects(sheet.state.get("effects"))?;
    if effects.iter().any(|effect| {
        effect
            .item_curse
            .as_ref()
            .is_some_and(|curse| curse.item_id == item.id)
            && effect.reference.as_ref() == Some(&reference)
            && effect.source_release_id == Some(release)
    }) {
        return Ok(None);
    }
    pin_reference(
        tx,
        campaign,
        sheet.account_id,
        sheet.id,
        release,
        &reference,
    )
    .await?;
    let id = Uuid::new_v4();
    effects.push(Effect {
        id,
        name: "Maledizione".into(),
        description: String::new(),
        reference: Some(reference),
        source_release_id: Some(release),
        operational: true,
        concentration: false,
        concentration_id: None,
        declared_modifiers: Vec::new(),
        summon_resistance: None,
        condition: None,
        duration: None,
        definition: None,
        exhaustion: None,
        lifecycle: None,
        physical_bonus_nonce: None,
        item_control: None,
        timed_item: None,
        suppressed_by: Default::default(),
        suppression_source: false,
        antimagic_area_immune: false,
        cast_origin: None,
        item_curse: Some(Source {
            item_id: item.id,
            definition,
        }),
        restrict_movement_and_actions: false,
        forced_incapacitation: false,
        whole_target_inside: false,
    });
    sheet.state["effects"] = json!(effects);
    Ok(Some(id))
}

pub(super) fn modifiers(effect: &Effect) -> impl Iterator<Item = Modifier> + use<'_> {
    effect
        .item_curse
        .iter()
        .filter(|_| !effect.suppressed())
        .flat_map(|source| {
            source
                .definition
                .vulnerabilities
                .iter()
                .map(|damage_type| Modifier::Vulnerability {
                    damage_type: Some(*damage_type),
                })
        })
}

pub(super) fn protect(effect: &Effect) -> Result<()> {
    if effect.item_curse.is_some() {
        return Err(Problem::conflict(
            "Usa la rimozione della maledizione o registra la decisione del Dungeon Master.",
        ));
    }
    Ok(())
}

pub(in crate::platform) fn removes(reference: &EntryRef, data: &Value) -> bool {
    if let Some(raw) = data.get("removesItemCurses") {
        return serde_json::from_value::<RemoveItemCurses>(raw.clone())
            .is_ok_and(|rule| rule.version == 1);
    }
    let qualified_revision = match reference.pack_version.as_str() {
        "1.1.0" if reference.pack_id == "official.phb-2024" => 1,
        "1.2.0" => 2,
        "1.3.0" => 3,
        "1.4.0" => 4,
        "1.5.0" => 5,
        _ => return false,
    };
    matches!(
        (reference.pack_id.as_str(), reference.entry_id.as_str()),
        ("official.phb-2014", "spell.phb-2014.n-3-remove-curse")
            | ("official.phb-2024", "spell.phb-2024.n-3-remove-curse")
    ) && reference.revision == qualified_revision
        && data["range"]["kind"] == "touch"
        && data["duration"]["kind"] == "instantaneous"
}

pub(super) async fn remove_with_cast(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: &CastEffect<'_>,
    owner: Uuid,
    state: &mut Value,
    revision: i32,
) -> Result<bool> {
    let data: Value = sqlx::query_scalar(
        "SELECT e.entry->'data' FROM grimoria.catalog_entry_details e
         WHERE (e.release_id,e.pack_id,e.version,e.entry_id,e.revision)=($1,$2,$3,$4,$5)",
    )
    .bind(cast.release)
    .bind(&cast.source.pack_id)
    .bind(&cast.source.pack_version)
    .bind(&cast.source.entry_id)
    .bind(cast.source.revision)
    .fetch_one(&mut **tx)
    .await?;
    if !removes(cast.source, &data) {
        return Ok(false);
    }
    if cast.whole_target_inside || cast.concentration.is_some() {
        return Err(Problem::bad(
            "La fonte rimuove la maledizione sul personaggio toccato.",
        ));
    }
    if suppression::blocks_casting(state)? {
        return Err(Problem::conflict(
            "L’area di antimagia impedisce all’incantesimo di raggiungere il personaggio.",
        ));
    }
    let (ended, effects): (Vec<_>, Vec<_>) = decode_effects(state.get("effects"))?
        .into_iter()
        .partition(|effect| effect.item_curse.is_some());
    state["effects"] = json!(effects);
    sqlx::query(
        "UPDATE grimoria.character_sheets SET state=$3,updated_at=clock_timestamp()
         WHERE (campaign_id,character_id)=($1,$2)",
    )
    .bind(cast.campaign)
    .bind(cast.character)
    .bind(DbJson(&state))
    .execute(&mut **tx)
    .await?;
    let ids: Vec<_> = ended.iter().map(|effect| effect.id).collect();
    let kind = "character.item_curses_lifted";
    let event_id = record_event(
        tx,
        cast.campaign,
        actor,
        GameEvent {
            kind,
            session_id: Some(cast.session),
            character_id: Some(cast.character),
            command_id: Some(cast.command),
            before: json!({"effectIds":ids,"_dmDetails":true}),
            after: json!({"castSource":cast.source,"_dmDetails":true}),
            disclosure: None,
        },
    )
    .await?;
    append_history(
        tx,
        cast.campaign,
        cast.character,
        revision,
        actor.account_id,
        kind,
        json!({"endedEffectIds":ids,"gameEventId":event_id}),
    )
    .await?;
    changed_for_character(tx, cast.campaign, owner, "character.sheet_changed").await?;
    Ok(true)
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::platform) enum Attraction {
    NoneInRange,
    Nearby {
        character_id: Uuid,
        effect_id: Uuid,
        distance_feet: u8,
    },
}

pub(in crate::platform) struct Bearer {
    pub character_id: Uuid,
    pub name: String,
    pub active_attractions: Vec<(Uuid, u8)>,
}

pub(in crate::platform) async fn bearers(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    exclude: Option<Uuid>,
) -> Result<Vec<Bearer>> {
    let rows: Vec<(Uuid, String, Value)> = sqlx::query_as(
        "SELECT c.id AS character_id,c.name,s.state->'effects' AS effects
         FROM grimoria.characters c JOIN grimoria.character_sheets s
           ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.accounts a ON a.id=c.account_id
         LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id
         WHERE c.campaign_id=$1 AND c.status='active' AND c.id IS DISTINCT FROM $2
           AND m.revoked_at IS NULL AND NOT a.suspended
           AND l.death_state IS DISTINCT FROM 'finalized'
           AND s.state->'effects' @? '$[*].itemCurse.definition.rangedWeaponAttraction'
         ORDER BY c.id",
    )
    .bind(campaign)
    .bind(exclude)
    .fetch_all(&mut **tx)
    .await?;
    let mut bearers = Vec::new();
    for (character_id, name, effects) in rows {
        let active_attractions: Vec<_> = decode_effects(Some(&effects))?
            .into_iter()
            .filter(|effect| !effect.suppressed())
            .filter_map(|effect| {
                let range = effect.item_curse?.definition.ranged_weapon_attraction?;
                Some((effect.id, range))
            })
            .collect();
        if !active_attractions.is_empty() {
            bearers.push(Bearer {
                character_id,
                name,
                active_attractions,
            });
        }
    }
    Ok(bearers)
}

pub(in crate::platform) fn resolve_attraction(
    candidates: &[Bearer],
    declaration: Option<&Attraction>,
) -> Result<Option<(Uuid, Uuid, u8)>> {
    match declaration {
        Some(Attraction::NoneInRange) => Ok(None),
        None if candidates.is_empty() => Ok(None),
        None => Err(Problem::conflict(
            "Attesta se un portatore della maledizione è entro 10 piedi dal bersaglio.",
        )),
        Some(Attraction::Nearby {
            character_id,
            effect_id,
            distance_feet,
        }) => {
            let bearer = candidates
                .iter()
                .find(|row| row.character_id == *character_id)
                .ok_or_else(Problem::missing)?;
            let range = bearer
                .active_attractions
                .iter()
                .copied()
                .find(|(id, _)| id == effect_id)
                .map(|(_, range)| range)
                .ok_or_else(Problem::missing)?;
            if *distance_feet > range {
                return Err(Problem::bad(
                    "Il portatore della maledizione è oltre la portata.",
                ));
            }
            Ok(Some((*character_id, *effect_id, *distance_feet)))
        }
    }
}
