use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, Mutation, Problem, Result, Sheet, Tx, complete, equipment, item,
    lock_campaign, quantity, reserve, secret,
    wallet::{Coins, reason},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Distribution {
    Each,
    Total,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::platform) enum InventoryReward {
    GrantItem {
        item: item::ItemInput,
        quantity: i64,
        distribution: Distribution,
        reason: Option<String>,
    },
    GrantCoins {
        coins: Coins,
        distribution: Distribution,
        reason: Option<String>,
    },
    RevealProperty {
        item_id: Uuid,
        property_id: Uuid,
    },
}

impl InventoryReward {
    pub(in crate::platform) fn validate(&self) -> Result<()> {
        match self {
            Self::GrantItem {
                item,
                quantity: count,
                reason: note,
                ..
            } => {
                quantity(*count)?;
                item.validate()?;
                reason(note.as_deref(), "Assegnazione di inventario")?;
            }
            Self::GrantCoins {
                coins,
                reason: note,
                ..
            } => {
                coins.amount()?;
                reason(note.as_deref(), "Assegnazione di monete")?;
            }
            Self::RevealProperty {
                item_id,
                property_id,
            } => {
                if item_id.is_nil() || property_id.is_nil() {
                    return Err(Problem::bad(
                        "Seleziona un oggetto e una proprietà riservata.",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Small receipts for the staff monitor. Secret values and complete item
    /// definitions stay in the immutable revision and the inventory domain.
    pub(in crate::platform) async fn staff_allocations(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &GameActor,
        recipients: &[Uuid],
    ) -> Result<Value> {
        if !actor.is_dm {
            return Err(Problem::forbidden());
        }
        let (name, property) = match self {
            Self::GrantItem { item, .. } => {
                let prepared = item::prepare(tx, campaign, actor, item).await?;
                (Some(prepared.public_name().to_owned()), None)
            }
            Self::RevealProperty {
                item_id,
                property_id,
            } => {
                let target = item::load(tx, campaign, *item_id).await?;
                (
                    Some(target.public_name().to_owned()),
                    Some(secret::find(&target, *property_id)?.label),
                )
            }
            Self::GrantCoins { .. } => (None, None),
        };
        let allocations = self.distribute(recipients)?.into_iter().map(|(recipient,reward)| {
            let detail = match reward {
                Self::GrantItem {quantity,..} => json!({"kind":"grantItem","quantity":quantity,"item":{"name":name}}),
                Self::GrantCoins {coins,..} => json!({"kind":"grantCoins","coins":coins}),
                Self::RevealProperty {..} => json!({"kind":"revealProperty","item":{"name":name},"propertyLabel":property}),
            };
            (recipient,detail)
        }).collect::<Vec<_>>();
        Ok(json!(allocations))
    }

    pub(in crate::platform) fn is_group_total(&self) -> bool {
        matches!(
            self,
            Self::GrantItem {
                distribution: Distribution::Total,
                ..
            } | Self::GrantCoins {
                distribution: Distribution::Total,
                ..
            }
        )
    }

    pub(in crate::platform) fn distribute(&self, recipients: &[Uuid]) -> Result<Vec<(Uuid, Self)>> {
        self.validate()?;
        let recipients = normalize(recipients)?;
        let count = recipients.len() as i64;
        let portion = |value: i64, position: usize| {
            value / count + i64::from((position as i64) < value % count)
        };
        let mut coins_remaining = match self {
            Self::GrantCoins { coins, .. } => *coins,
            _ => Coins::default(),
        };
        let mut allocations = Vec::new();
        for (index, recipient) in recipients.into_iter().enumerate() {
            let allocation = match self {
                Self::GrantItem {
                    item,
                    quantity,
                    distribution: Distribution::Total,
                    reason,
                } => {
                    let quantity = portion(*quantity, index);
                    (quantity > 0).then(|| Self::GrantItem {
                        item: item.clone(),
                        quantity,
                        distribution: Distribution::Each,
                        reason: reason.clone(),
                    })
                }
                Self::GrantCoins {
                    coins,
                    distribution: Distribution::Total,
                    reason,
                } => {
                    let amount = portion(coins.amount()?, index);
                    let (coins, remainder) = coins_remaining.split_value(amount)?;
                    coins_remaining = remainder;
                    (amount > 0).then(|| Self::GrantCoins {
                        coins,
                        distribution: Distribution::Each,
                        reason: reason.clone(),
                    })
                }
                _ => Some(self.clone()),
            };
            if let Some(reward) = allocation {
                allocations.push((recipient, reward));
            }
        }
        Ok(allocations)
    }
}

fn normalize(recipients: &[Uuid]) -> Result<Vec<Uuid>> {
    super::validate_ids(recipients)?;
    let mut recipients = recipients.to_vec();
    recipients.sort_unstable();
    Ok(recipients)
}

pub(in crate::platform) async fn validate_reward_references(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    reward: &InventoryReward,
) -> Result<()> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    crate::platform::catalog::provenance::ensure_safe(tx, campaign).await?;
    reward.validate()?;
    match reward {
        InventoryReward::GrantItem { item, .. } => {
            item::prepare(tx, campaign, actor, item).await?;
        }
        InventoryReward::RevealProperty {
            item_id,
            property_id,
        } => {
            let item = item::load(tx, campaign, *item_id).await?;
            secret::find(&item, *property_id)?;
        }
        InventoryReward::GrantCoins { .. } => {}
    }
    Ok(())
}

pub(in crate::platform) async fn grant_narrative_reward(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    command_id: Uuid,
    recipients: &[Uuid],
    reward: &InventoryReward,
) -> Result<Value> {
    use crate::platform::options::require_module_tx;

    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    crate::platform::catalog::provenance::ensure_safe(tx, campaign).await?;
    require_module_tx(tx, campaign, "character-builder").await?;
    let recipients = normalize(recipients)?;
    lock_campaign(tx, campaign, true).await?;
    let meta = CommandMeta {
        protocol_version: 1,
        command_id,
    };
    // Authorize current targets before replaying. The fingerprint carries the
    // immutable activation, not revisions changed by the effect itself.
    let mut sheets = super::lock_sheets(tx, campaign, &recipients).await?;
    super::require_recipients(&sheets, &recipients)?;
    if let Some(outcome) = reserve(
        tx,
        campaign,
        actor,
        &meta,
        "inventory.narrative_reward",
        &(&recipients, reward),
    )
    .await?
    {
        return Ok(outcome);
    }
    let session_id = super::super::live_session(tx, campaign).await?;
    let mut mutation = Mutation::new(campaign, actor, meta, session_id);
    grant(tx, &mut mutation, &mut sheets, &recipients, reward).await?;
    let result = mutation.result(None, false);
    complete(tx, campaign, actor, &meta, &result).await?;
    Ok(result)
}

pub(super) async fn grant(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheets: &mut [Sheet],
    recipients: &[Uuid],
    reward: &InventoryReward,
) -> Result<()> {
    let allocations = reward.distribute(recipients)?;
    let campaign = mutation.campaign;
    if let InventoryReward::RevealProperty {
        item_id,
        property_id,
    } = reward
    {
        let item = item::load(tx, campaign, *item_id).await?;
        let property = secret::find(&item, *property_id)?;
        for (recipient, _) in allocations {
            let sheet = super::target_mut(sheets, recipient)?;
            secret::change(tx, mutation, &item, &property, sheet, true).await?;
        }
        return Ok(());
    }

    // Snapshot one definition from the pinned release. Creating separate
    // instances copies only the immutable definition and initial values.
    let prepared = if let InventoryReward::GrantItem { item, .. } = reward {
        Some(item::prepare(tx, campaign, mutation.actor, item).await?)
    } else {
        None
    };
    for (recipient, allocation) in allocations {
        let sheet = super::target_mut(sheets, recipient)?;
        match allocation {
            InventoryReward::GrantItem {
                quantity,
                reason: note,
                ..
            } => {
                equipment::seed(tx, campaign, recipient, &sheet.state, &sheet.build).await?;
                let ids = item::insert(
                    tx,
                    campaign,
                    item::Location::Character(recipient),
                    quantity,
                    prepared.as_ref().ok_or_else(Problem::internal)?,
                )
                .await?;
                mutation.change(tx, sheet, "inventory.item_assigned", json!({}), json!({
                    "itemIds": ids, "quantity": quantity, "reason": reason(note.as_deref(), "Assegnazione di inventario")?,
                })).await?;
                mutation.set("itemId", json!(ids[0]));
            }
            InventoryReward::GrantCoins {
                coins,
                reason: note,
                ..
            } => {
                let before = sheet.wallet()?;
                let after = before.add(coins)?;
                mutation
                    .wallet(
                        tx,
                        sheet,
                        "inventory.wallet_assigned",
                        before,
                        after,
                        coins,
                        reason(note.as_deref(), "Assegnazione di monete")?,
                    )
                    .await?;
            }
            InventoryReward::RevealProperty { .. } => return Err(Problem::internal()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn total_distribution_is_order_independent_and_conserves_copper() {
        let ids = [Uuid::from_u128(3), Uuid::from_u128(1), Uuid::from_u128(2)];
        let reward: InventoryReward = serde_json::from_value(json!({
            "kind":"grantCoins","coins":{"cp":2},"distribution":"total"
        }))
        .unwrap();
        let shares = reward.distribute(&ids).unwrap();
        assert_eq!(shares.len(), 2);
        for (index, (id, share)) in shares.into_iter().enumerate() {
            assert_eq!(id, Uuid::from_u128(index as u128 + 1));
            let InventoryReward::GrantCoins { coins, .. } = share else {
                panic!("monete");
            };
            assert_eq!(coins.value().unwrap(), 1);
        }
        assert!(reward.distribute(&[ids[0], ids[0]]).is_err());
        let reward: InventoryReward = serde_json::from_value(json!({
            "kind":"grantCoins","coins":{"gp":50},"distribution":"total"
        }))
        .unwrap();
        let shares = reward.distribute(&ids[0..2]).unwrap();
        assert_eq!(json!(shares[0].1)["coins"]["gp"], 25);
        assert_eq!(json!(shares[1].1)["coins"]["gp"], 25);
    }
}
