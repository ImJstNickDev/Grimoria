use std::collections::BTreeMap;

use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::platform::{events, narrative_notices};

const NOTICE_KIND: &str = "inventoryOffer";

use super::{
    GameActor, Mutation, Problem, Result, Sheet, Tx, check_revision, item, quantity, secret,
    target, target_mut, wallet::reason,
};

#[derive(sqlx::FromRow)]
pub(super) struct Offer {
    pub id: Uuid,
    pub item_id: Uuid,
    pub sender_character_id: Uuid,
    sender_joined_at: OffsetDateTime,
    pub recipient_character_id: Uuid,
    recipient_joined_at: OffsetDateTime,
    quantity: i64,
    reason: String,
    status: String,
    revision: i32,
    created_at: OffsetDateTime,
}

#[derive(Clone, Copy)]
pub(super) enum Response {
    Accept,
    Decline,
    Cancel,
}

impl Response {
    fn status(self) -> &'static str {
        match self {
            Self::Accept => "accepted",
            Self::Decline => "declined",
            Self::Cancel => "cancelled",
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Accept => "inventory.offer_accepted",
            Self::Decline => "inventory.offer_declined",
            Self::Cancel => "inventory.offer_cancelled",
        }
    }
}

pub(super) async fn lookup(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &Sheet,
    response: Response,
    offer: Uuid,
) -> Result<Offer> {
    let offer: Offer = sqlx::query_as(
        "SELECT id,item_id,sender_character_id,sender_joined_at,recipient_character_id,
                recipient_joined_at,quantity,reason,status,revision,created_at
         FROM grimoria.inventory_offers WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(offer)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    let (character, joined_at) = match response {
        Response::Cancel => (offer.sender_character_id, offer.sender_joined_at),
        _ => (offer.recipient_character_id, offer.recipient_joined_at),
    };
    if character != sheet.id || joined_at != sheet.joined_at {
        return Err(Problem::missing());
    }
    Ok(offer)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn create(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheets: &mut [Sheet],
    anchor: Uuid,
    to: Uuid,
    item_id: Uuid,
    expected_revision: i32,
    count: i64,
    note: Option<&str>,
) -> Result<()> {
    quantity(count)?;
    let sender = target(sheets, anchor)?;
    let recipient = target(sheets, to)?;
    if anchor == to {
        return Err(Problem::bad("Scegli un altro personaggio."));
    }
    let item = item::owned(tx, mutation.campaign, anchor, item_id, expected_revision).await?;
    item::authorize_transfer(mutation.actor, &item)?;
    if item.quantity < count {
        return Err(Problem::conflict("La quantità disponibile è cambiata."));
    }
    if count < item.quantity && super::equipment::requires_instance(&item.definition, &item.runtime)
    {
        return Err(Problem::conflict(
            "Questo esemplare deve essere offerto intero.",
        ));
    }
    let offer = Uuid::new_v4();
    let reason = reason(note, "Offerta di un oggetto")?;
    sqlx::query(
        "INSERT INTO grimoria.inventory_offers
             (id,campaign_id,item_id,sender_character_id,sender_joined_at,recipient_character_id,
              recipient_joined_at,quantity,reason)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(offer)
    .bind(mutation.campaign)
    .bind(item_id)
    .bind(anchor)
    .bind(sender.joined_at)
    .bind(to)
    .bind(recipient.joined_at)
    .bind(count)
    .bind(&reason)
    .execute(&mut **tx)
    .await?;
    let recipient_account = recipient.account_id;
    narrative_notices::enqueue(
        tx,
        mutation.campaign,
        mutation.session_id,
        mutation.actor.account_id,
        recipient_account,
        Some(to),
        NOTICE_KIND,
        offer,
        &narrative_notices::NoticePolicy::default(),
    )
    .await?;
    events::changed_for(
        tx,
        mutation.campaign,
        recipient_account,
        "narrative.notices",
    )
    .await?;
    for (character, direction) in [(anchor, "outgoing"), (to, "incoming")] {
        let target = target_mut(sheets, character)?;
        mutation
            .change(
                tx,
                target,
                "inventory.offer_created",
                json!({}),
                json!({
                    "offerId":offer,"quantity":count,"direction":direction,"reason":reason,
                }),
            )
            .await?;
    }
    mutation.set("offerId", json!(offer));
    Ok(())
}

pub(super) async fn respond(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheets: &mut [Sheet],
    offer: &Offer,
    response: Response,
    expected_revision: i32,
) -> Result<()> {
    let campaign = mutation.campaign;
    check_revision(expected_revision, offer.revision)?;
    if offer.status != "pending" {
        return Err(Problem::conflict("L’offerta è già conclusa."));
    }
    let sender = target(sheets, offer.sender_character_id)
        .ok()
        .filter(|sheet| sheet.eligible && sheet.joined_at == offer.sender_joined_at);
    let recipient = target(sheets, offer.recipient_character_id)
        .ok()
        .filter(|sheet| sheet.eligible && sheet.joined_at == offer.recipient_joined_at);
    let valid_sender = sender.is_some();
    let valid_recipient = recipient.is_some();
    let moved = if matches!(response, Response::Accept) {
        let item = item::load(tx, campaign, offer.item_id).await?;
        if !valid_sender
            || !valid_recipient
            || item.character_id != Some(offer.sender_character_id)
            || item.quantity < offer.quantity
        {
            return Err(Problem::conflict(
                "L’esemplare offerto non è più disponibile.",
            ));
        }
        item::authorize_transfer(mutation.actor, &item)?;
        if !super::super::transformation::equipment_available(
            &sender.ok_or_else(Problem::missing)?.state,
            Some(item.id),
        )? {
            return Err(Problem::conflict("L’oggetto è fuso con la forma corrente."));
        }
        let moved = item::move_item(
            tx,
            campaign,
            &item,
            offer.quantity,
            item::Location::Character(offer.recipient_character_id),
        )
        .await?;
        mutation.set("itemId", json!(moved));
        Some(moved)
    } else {
        None
    };
    sqlx::query(
        "UPDATE grimoria.inventory_offers SET status=$3,revision=revision+1 WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign).bind(offer.id).bind(response.status()).execute(&mut **tx).await?;
    if let Some(recipient) = recipient {
        narrative_notices::retire(
            tx,
            campaign,
            recipient.account_id,
            NOTICE_KIND,
            offer.id,
            false,
        )
        .await?;
        events::changed_for(tx, campaign, recipient.account_id, "narrative.notices").await?;
    }
    for (character, direction, eligible) in [
        (offer.sender_character_id, "outgoing", valid_sender),
        (offer.recipient_character_id, "incoming", valid_recipient),
    ] {
        if eligible {
            let target = target_mut(sheets, character)?;
            let mut after = json!({
                "offerId":offer.id,"quantity":offer.quantity,"status":response.status(),
                "direction":direction,"reason":offer.reason,
            });
            if direction == "incoming"
                && let Some(id) = moved
            {
                after["itemId"] = json!(id);
            }
            mutation
                .change(
                    tx,
                    target,
                    response.kind(),
                    json!({"status":"pending"}),
                    after,
                )
                .await?;
        }
    }
    mutation.set("offerId", json!(offer.id));
    Ok(())
}

pub(super) async fn list(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    people: &BTreeMap<Uuid, String>,
) -> Result<Vec<Value>> {
    if !actor.is_dm && !sheet.eligible {
        return Ok(Vec::new());
    }
    let offers: Vec<Offer> = sqlx::query_as(
        "SELECT o.id,o.item_id,o.sender_character_id,o.sender_joined_at,o.recipient_character_id,
                o.recipient_joined_at,o.quantity,o.reason,o.status,o.revision,o.created_at
         FROM grimoria.inventory_offers o
         WHERE o.campaign_id=$1 AND (
              (o.sender_character_id=$2 AND ($4 OR o.sender_joined_at=$3))
              OR (o.recipient_character_id=$2 AND ($4 OR o.recipient_joined_at=$3))
         )
         AND ($4 OR o.status<>'pending' OR NOT EXISTS (
             SELECT FROM (VALUES (o.sender_character_id,o.sender_joined_at),
                                 (o.recipient_character_id,o.recipient_joined_at)) p(id,joined)
             WHERE NOT EXISTS (
                 SELECT FROM grimoria.characters c JOIN grimoria.memberships m
                   ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
                 JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
                 WHERE (c.campaign_id,c.id)=($1,p.id) AND c.status='active'
                   AND m.role='player' AND m.revoked_at IS NULL AND m.joined_at=p.joined
             )
         ))
         ORDER BY (o.status='pending') DESC,o.created_at DESC,o.id",
    )
    .bind(campaign)
    .bind(sheet.id)
    .bind(sheet.joined_at)
    .bind(actor.is_dm)
    .fetch_all(&mut **tx)
    .await?;
    let mut views = Vec::new();
    for offer in offers {
        let item = item::load(tx, campaign, offer.item_id).await?;
        let outgoing = offer.sender_character_id == sheet.id;
        let counterparty = if outgoing {
            offer.recipient_character_id
        } else {
            offer.sender_character_id
        };
        let projected = secret::view_item(tx, campaign, actor, &item).await?;
        let available =
            item.character_id == Some(offer.sender_character_id) && item.quantity >= offer.quantity;
        let counterparty_name = people
            .get(&counterparty)
            .map(String::as_str)
            .unwrap_or("Personaggio");
        views.push(json!({
            "id":offer.id,"revision":offer.revision,"status":offer.status,
            "direction":if outgoing {"outgoing"} else {"incoming"},
            "counterpartyName":counterparty_name,"quantity":offer.quantity,
            "reason":offer.reason,"createdAt":super::timestamp(offer.created_at)?,
            "available":available,
            "item":{"name":projected["name"],"description":projected["description"]},
        }));
    }
    Ok(views)
}
