use super::*;

pub(in crate::platform::game) async fn targets(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
) -> Result<Vec<Value>> {
    let owned = items(tx, campaign, character).await?;
    let mut visible = object_form::targets(tx, campaign, actor, character).await?;
    visible.extend(owned.iter().filter(|item| item.quantity == 1).map(|item| {
        json!({"kind":"object","id":item.id,"revision":item.revision,"name":item.public_name()})
    }));
    Ok(visible)
}

pub(in crate::platform::game) async fn facts(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    object: Uuid,
    expected_revision: i32,
) -> Result<Value> {
    let authorized = targets(tx, campaign, actor, character)
        .await?
        .into_iter()
        .any(|target| target["id"] == json!(object) && target["revision"] == expected_revision);
    if !authorized {
        return Err(Problem::missing());
    }
    let item = item::load(tx, campaign, object).await?;
    item.matches(expected_revision)?;
    if item.quantity != 1 {
        return Err(Problem::missing());
    }
    if !super::super::effects::suppression::magical_item(&item.definition) {
        return Ok(json!({"status":"tableAdjudication"}));
    }
    let attunement = equipment::attunement_required(&item.definition);
    let charges = item.runtime["charges"]["current"].as_u64();
    Ok(json!({"status":"itemFacts","requiresAttunement":attunement,"charges":charges}))
}
