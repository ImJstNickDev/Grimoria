use grimoria_compendium::rules::{AttackMode, AttackRedirection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{attunement, attunement_required, mechanics};
use crate::platform::{
    Problem, Result,
    combat::AbilityCombat,
    equipment_errata::EquipmentRule,
    game::{self, GameActor, GameEvent, Tx, inventory},
};

pub(super) fn definition(item: &Value) -> Option<AttackRedirection> {
    if mechanics::kind(item) != Some("shield") {
        return None;
    }
    if let Some(raw) = item.pointer("/mechanics/data/attackRedirection") {
        return serde_json::from_value::<AttackRedirection>(raw.clone())
            .ok()
            .filter(|rule| rule.valid());
    }
    (EquipmentRule::for_item(item) == Some(EquipmentRule::ArrowCatchingShield)).then_some(
        AttackRedirection {
            version: 1,
            distance_feet: 5,
        },
    )
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Declaration {
    pub character_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    distance_feet: u8,
    held: bool,
    reaction_confirmed: bool,
}

pub(in crate::platform) struct Attack {
    pub mode: Option<AttackMode>,
    pub attacker_id: Uuid,
    pub original_character_id: Option<Uuid>,
    pub original_target: Value,
    pub command_id: Uuid,
}

pub(in crate::platform) async fn apply(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    actor: &GameActor,
    attack: Attack,
    declaration: &Declaration,
) -> Result<()> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let interceptor = declaration.character_id;
    if attack.mode != Some(AttackMode::Ranged)
        || interceptor == attack.attacker_id
        || attack.original_character_id == Some(interceptor)
        || !declaration.held
        || !declaration.reaction_confirmed
    {
        return Err(Problem::bad(
            "Attesta un attacco a distanza, lo scudo impugnato e la scelta di deviare il tiro.",
        ));
    }
    let mut combat = AbilityCombat::read(tx, campaign, interceptor, actor, true)
        .await?
        .filter(|combat| combat.live_boundary(session))
        .ok_or_else(|| {
            Problem::conflict("La deviazione richiede una reazione nell’incontro attivo.")
        })?;
    let (owner, state): (Uuid, sqlx::types::Json<Value>) = sqlx::query_as(
        "SELECT c.account_id,s.state FROM grimoria.character_sheets s
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(s.campaign_id,s.character_id)
         WHERE (s.campaign_id,s.character_id)=($1,$2) AND c.status='active' FOR UPDATE OF s",
    )
    .bind(campaign)
    .bind(interceptor)
    .fetch_one(&mut **tx)
    .await?;
    let items = inventory::items(tx, campaign, interceptor).await?;
    let item = items
        .iter()
        .find(|item| item.id == declaration.item_id && item.quantity == 1)
        .ok_or_else(Problem::missing)?;
    let definition = definition(&item.definition)
        .ok_or_else(|| Problem::bad("Lo scudo selezionato non offre questa reazione."))?;
    if declaration.distance_feet > definition.distance_feet {
        return Err(Problem::bad(
            "Il bersaglio originale è oltre la portata della deviazione.",
        ));
    }
    if item.revision != declaration.item_revision
        || item.runtime["equipped"] != true
        || (attunement_required(&item.definition)
            && (item.runtime["attuned"] != true
                || !attunement::meets_stored_requirement(tx, campaign, actor, item).await?))
    {
        return Err(Problem::conflict(
            "Aggiorna lo scudo equipaggiato e la sua eventuale sintonia.",
        ));
    }
    if !game::transformation::equipment_available(&state, Some(item.id))?
        || game::effects::suppression::item_suppressed(&state, item.id, &item.definition)?
    {
        return Err(Problem::conflict(
            "La proprietà di deviazione dello scudo è sospesa.",
        ));
    }
    combat
        .spell_payment(tx, campaign, actor, "reaction", None, true)
        .await?;
    game::record_event(tx, campaign, actor, GameEvent {
        kind: "combat.attack_redirected",
        session_id: Some(session),
        character_id: Some(interceptor),
        command_id: Some(attack.command_id),
        before: json!({"target":attack.original_target,"_dmDetails":true}),
        after: json!({"target":{"kind":"character","characterId":interceptor},
            "itemId":item.id,"reference":item.definition["reference"],"distanceFeet":declaration.distance_feet,
            "_dmDetails":true}),
        disclosure: None,
    }).await?;
    game::changed_for_character(tx, campaign, owner, "character.sheet_changed").await
}
