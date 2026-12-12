use super::*;
use crate::platform::game::transformation::{Definition, Selection};
use serde::Deserialize;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::game) struct DropItem {
    item_id: Uuid,
    revision: i32,
}

pub(in crate::platform::game) struct Change<'a> {
    pub campaign: Uuid,
    pub character: Uuid,
    pub session: Uuid,
    pub command: CommandMeta,
    pub definition: &'a Definition,
    pub selection: &'a Selection,
}

/// The caller holds the inventory campaign lock and the recipient's sheet lock.
pub(in crate::platform::game) async fn apply(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    change: Change<'_>,
) -> Result<Option<Uuid>> {
    let Selection { worn, dropped, .. } = change.selection;
    if worn.is_empty() && dropped.is_empty() {
        return Ok(None);
    }
    change.definition.validate_gear_choices(change.selection)?;
    require_module_tx(tx, change.campaign, "character-builder").await?;
    let mut sheet = sheet(tx, change.campaign, change.character, actor).await?;
    if !actor.is_dm || !sheet.active || !sheet.alive {
        return Err(Problem::forbidden());
    }

    let mut selected = worn.clone();
    if !worn.is_empty() {
        let available: BTreeSet<_> = items(tx, change.campaign, change.character)
            .await?
            .into_iter()
            .map(|item| item.id)
            .collect();
        if !worn.is_subset(&available) {
            return Err(Problem::missing());
        }
    }

    let mut physical = Vec::new();
    for choice in dropped {
        if !selected.insert(choice.item_id) {
            return Err(Problem::bad(
                "Assegna una sola destinazione a ogni oggetto.",
            ));
        }
        let item = owned(
            tx,
            change.campaign,
            change.character,
            choice.item_id,
            choice.revision,
        )
        .await?;
        item::authorize_transfer(actor, &item)?;
        physical.push(item);
    }
    if physical.is_empty() {
        return Ok(None);
    }

    let mut mutation = Mutation::new(change.campaign, actor, change.command, Some(change.session));
    let deposit = deposit::insert(
        tx,
        &mutation,
        Some(&sheet),
        None,
        "Equipaggiamento lasciato a terra durante il cambio di forma",
        "",
        deposit::Audience::Hidden,
        Coins::default(),
    )
    .await?;
    let mut instances = Vec::new();
    for item in physical {
        let id = item::move_item(
            tx,
            change.campaign,
            &item,
            item.quantity,
            item::Location::Deposit(deposit),
        )
        .await?;
        instances.push(id);
    }
    mutation
        .change(
            tx,
            &mut sheet,
            "inventory.form_items_dropped",
            json!({}),
            json!({"depositId":deposit,"items":instances}),
        )
        .await?;
    deposit::register(&mut mutation, tx, deposit, "inventory.deposit_item_dropped").await?;
    Ok(Some(deposit))
}
