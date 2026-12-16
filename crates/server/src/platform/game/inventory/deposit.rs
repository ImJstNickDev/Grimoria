use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as DbJson;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    GameActor, Mutation, Problem, Result, Sheet, Tx,
    command::Direction,
    item, quantity, secret,
    wallet::{Coins, reason},
};
use crate::platform::events;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Audience {
    Hidden,
    Campaign,
    Selected,
}

impl Audience {
    fn key(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Campaign => "campaign",
            Self::Selected => "selected",
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NewItem {
    pub item: item::ItemInput,
    pub quantity: i64,
}

#[derive(sqlx::FromRow)]
pub(super) struct Deposit {
    pub id: Uuid,
    pub origin_character_id: Option<Uuid>,
    origin_joined_at: Option<OffsetDateTime>,
    name: String,
    context: String,
    description: String,
    audience: String,
    available: bool,
    returned: bool,
    revision: i32,
    coins: DbJson<Coins>,
    created_at: OffsetDateTime,
}

impl Deposit {
    fn can_return(&self, actor: &GameActor, sheet: &Sheet) -> bool {
        !self.returned
            && self.origin_character_id.is_some()
            && (actor.is_dm
                || self.available
                    && self.origin_character_id == Some(sheet.id)
                    && self.origin_joined_at == Some(sheet.joined_at))
    }

    fn verify(&self, revision: i32) -> Result<()> {
        super::check_revision(revision, self.revision)?;
        if self.returned {
            return Err(Problem::conflict("Il deposito è già rientrato."));
        }
        Ok(())
    }

    fn pickup(&self, revision: i32) -> Result<()> {
        self.verify(revision)?;
        if !self.available {
            return Err(Problem::conflict("Il deposito non è disponibile."));
        }
        Ok(())
    }
}

const COLUMNS: &str =
    "d.id,d.origin_character_id,d.origin_joined_at,d.name,d.context,d.description,
    d.audience,d.available,d.returned,d.revision,d.coins,d.created_at";

pub(super) async fn lookup(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    id: Uuid,
) -> Result<Deposit> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM grimoria.inventory_deposits d WHERE d.campaign_id=$1 AND d.id=$2
         AND ($3 OR (d.audience<>'hidden' AND NOT d.returned AND EXISTS (
             SELECT FROM grimoria.inventory_deposit_access a WHERE a.deposit_id=d.id
               AND a.character_id=$4 AND a.joined_at=$5
         )))"
    )))
    .bind(campaign)
    .bind(id)
    .bind(actor.is_dm)
    .bind(sheet.id)
    .bind(sheet.joined_at)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

pub(super) async fn audience_accounts(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    deposit: Uuid,
) -> Result<BTreeSet<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT m.account_id
         FROM grimoria.inventory_deposit_access d
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(d.campaign_id,d.character_id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
         WHERE d.campaign_id=$1 AND d.deposit_id=$2 AND c.status='active'
             AND m.revoked_at IS NULL AND m.joined_at=d.joined_at AND m.role='player'
         UNION
         SELECT m.account_id FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
         WHERE m.campaign_id=$1 AND m.revoked_at IS NULL AND m.role='dm'",
    )
    .bind(campaign)
    .bind(deposit)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect())
}

pub(super) async fn notify(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    accounts: BTreeSet<Uuid>,
) -> Result<()> {
    for account in accounts {
        events::changed_for(tx, campaign, account, "inventory.changed").await?;
    }
    Ok(())
}

async fn scope(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    deposit: Uuid,
    audience: Audience,
    recipients: &[Uuid],
) -> Result<()> {
    if audience == Audience::Selected {
        super::validate_ids(recipients)?;
    } else if !recipients.is_empty() {
        return Err(Problem::bad(
            "Seleziona un pubblico mirato per indicare i destinatari.",
        ));
    }
    sqlx::query(
        "DELETE FROM grimoria.inventory_deposit_access WHERE campaign_id=$1 AND deposit_id=$2",
    )
    .bind(campaign)
    .bind(deposit)
    .execute(&mut **tx)
    .await?;
    if audience != Audience::Hidden {
        sqlx::query(
            "INSERT INTO grimoria.inventory_deposit_access (campaign_id,deposit_id,character_id,joined_at)
             SELECT c.campaign_id,$2,c.id,m.joined_at
             FROM grimoria.characters c
             JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
             JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
             JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
             LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id
             WHERE c.campaign_id=$1 AND c.status='active' AND COALESCE(l.death_state='alive',true)
                 AND m.role='player' AND m.revoked_at IS NULL AND ($3 OR c.id=ANY($4))",
        )
        .bind(campaign).bind(deposit).bind(audience == Audience::Campaign).bind(recipients)
        .execute(&mut **tx).await?;
    }
    Ok(())
}

pub(super) async fn insert(
    tx: &mut Tx<'_>,
    mutation: &Mutation<'_>,
    origin: Option<&Sheet>,
    name: Option<&str>,
    context: &str,
    description: &str,
    audience: Audience,
    coins: Coins,
) -> Result<Uuid> {
    let name = name.unwrap_or(context);
    item::validate_text(name, 1, 160, "Indica un nome per il deposito.")?;
    item::validate_text(context, 1, 160, "Indica un contesto per il deposito.")?;
    item::validate_text(
        description,
        0,
        4_000,
        "Controlla la descrizione del deposito.",
    )?;
    coins.value()?;
    let deposit = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.inventory_deposits
             (id,campaign_id,session_id,origin_character_id,origin_joined_at,created_by,name,context,description,audience,coins)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(deposit).bind(mutation.campaign).bind(mutation.session_id)
    .bind(origin.map(|sheet| sheet.id)).bind(origin.map(|sheet| sheet.joined_at))
    .bind(mutation.actor.account_id).bind(name.trim()).bind(context.trim()).bind(description.trim())
    .bind(audience.key()).bind(DbJson(coins)).execute(&mut **tx).await?;
    scope(tx, mutation.campaign, deposit, audience, &[]).await?;
    Ok(deposit)
}

async fn touched(tx: &mut Tx<'_>, campaign: Uuid, deposit: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.inventory_deposits SET revision=revision+1 WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(deposit)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn update_coins(tx: &mut Tx<'_>, campaign: Uuid, deposit: Uuid, coins: Coins) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.inventory_deposits SET coins=$3,revision=revision+1 WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign).bind(deposit).bind(DbJson(coins)).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn register(
    mutation: &mut Mutation<'_>,
    tx: &mut Tx<'_>,
    deposit: Uuid,
    kind: &'static str,
) -> Result<()> {
    mutation
        .private_event(tx, kind, json!({"depositId":deposit}))
        .await?;
    mutation.set("depositId", json!(deposit));
    let campaign = mutation.campaign;
    let accounts = audience_accounts(tx, campaign, deposit).await?;
    notify(tx, campaign, accounts).await
}

pub(super) async fn create(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    name: Option<&str>,
    context: &str,
    description: &str,
    contents: &[NewItem],
    coins: Coins,
) -> Result<()> {
    if contents.len() > 100 {
        return Err(Problem::bad("Puoi aggiungere fino a 100 righe per volta."));
    }
    let id = insert(
        tx,
        mutation,
        None,
        name,
        context,
        description,
        Audience::Hidden,
        coins,
    )
    .await?;
    for row in contents {
        let prepared = item::prepare(tx, mutation.campaign, mutation.actor, &row.item).await?;
        let ids = item::insert(
            tx,
            mutation.campaign,
            item::Location::Deposit(id),
            row.quantity,
            &prepared,
        )
        .await?;
        mutation.set("itemId", json!(ids[0]));
    }
    register(mutation, tx, id, "inventory.deposit_created").await
}

pub(super) struct Configuration<'a> {
    pub audience: Audience,
    pub recipients: &'a [Uuid],
    pub available: bool,
    pub name: Option<&'a str>,
    pub context: Option<&'a str>,
    pub description: Option<&'a str>,
}

pub(super) async fn configure(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    deposit: &Deposit,
    revision: i32,
    form: Configuration<'_>,
) -> Result<()> {
    deposit.verify(revision)?;
    let campaign = mutation.campaign;
    let mut accounts = audience_accounts(tx, campaign, deposit.id).await?;
    let context = form.context.unwrap_or(&deposit.context);
    let description = form.description.unwrap_or(&deposit.description);
    let name = form.name.unwrap_or(&deposit.name);
    item::validate_text(name, 1, 160, "Indica un nome per il deposito.")?;
    item::validate_text(context, 1, 160, "Indica un contesto per il deposito.")?;
    item::validate_text(
        description,
        0,
        4_000,
        "Controlla la descrizione del deposito.",
    )?;
    scope(tx, campaign, deposit.id, form.audience, form.recipients).await?;
    sqlx::query(
        "UPDATE grimoria.inventory_deposits SET audience=$3,available=$4,context=$5,description=$6,name=$7,revision=revision+1
         WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign).bind(deposit.id).bind(form.audience.key()).bind(form.available)
    .bind(context.trim()).bind(description.trim()).bind(name.trim()).execute(&mut **tx).await?;
    accounts.extend(audience_accounts(tx, campaign, deposit.id).await?);
    mutation
        .private_event(
            tx,
            "inventory.deposit_configured",
            json!({
                "depositId":deposit.id,"available":form.available,"audience":form.audience,
            }),
        )
        .await?;
    mutation.set("depositId", json!(deposit.id));
    notify(tx, campaign, accounts).await
}

pub(super) async fn add(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    deposit: &Deposit,
    revision: i32,
    row: &NewItem,
) -> Result<()> {
    deposit.verify(revision)?;
    let campaign = mutation.campaign;
    let prepared = item::prepare(tx, campaign, mutation.actor, &row.item).await?;
    let ids = item::insert(
        tx,
        campaign,
        item::Location::Deposit(deposit.id),
        row.quantity,
        &prepared,
    )
    .await?;
    mutation.set("itemId", json!(ids[0]));
    touched(tx, campaign, deposit.id).await?;
    register(mutation, tx, deposit.id, "inventory.deposit_item_added").await
}

pub(super) async fn item_at(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    deposit: Uuid,
    id: Uuid,
    revision: i32,
) -> Result<item::Item> {
    let item = item::load(tx, campaign, id).await?;
    if item.deposit_id != Some(deposit) || item.quantity == 0 {
        return Err(Problem::missing());
    }
    item.matches(revision)?;
    Ok(item)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn remove(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    deposit: &Deposit,
    revision: i32,
    id: Uuid,
    item_revision: i32,
    count: i64,
    note: Option<&str>,
) -> Result<()> {
    deposit.verify(revision)?;
    quantity(count)?;
    let campaign = mutation.campaign;
    let item = item_at(tx, campaign, deposit.id, id, item_revision).await?;
    if item.quantity < count {
        return Err(Problem::conflict("La quantità disponibile è cambiata."));
    }
    item::set_quantity(tx, campaign, &item, item.quantity - count).await?;
    touched(tx, campaign, deposit.id).await?;
    mutation.private_event(tx,"inventory.deposit_item_correction_recorded",json!({
        "depositId":deposit.id,"itemId":id,"quantity":count,"reason":reason(note,"Correzione del deposito")?,
    })).await?;
    register(mutation, tx, deposit.id, "inventory.deposit_item_removed").await
}

pub(super) async fn adjust_coins(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    deposit: &Deposit,
    revision: i32,
    coins: Coins,
    direction: Option<Direction>,
    note: Option<&str>,
) -> Result<()> {
    deposit.verify(revision)?;
    coins.value()?;
    let before = deposit.coins.0;
    let after = match direction {
        Some(Direction::Credit) => {
            coins.amount()?;
            before.add(coins)?
        }
        Some(Direction::Debit) => before.pay(coins)?,
        None => coins,
    };
    update_coins(tx, mutation.campaign, deposit.id, after).await?;
    mutation.set("depositCoinsBefore", json!(before));
    mutation.set("depositCoinsAfter", json!(after));
    mutation.private_event(tx,"inventory.deposit_coin_correction_recorded",json!({
        "depositId":deposit.id,"before":before,"after":after,"reason":reason(note,"Correzione del deposito")?,
    })).await?;
    register(
        mutation,
        tx,
        deposit.id,
        "inventory.deposit_coins_corrected",
    )
    .await
}

async fn drop_target(
    tx: &mut Tx<'_>,
    mutation: &Mutation<'_>,
    sheet: &Sheet,
    existing: Option<(&Deposit, i32)>,
    name: Option<&str>,
    context: Option<&str>,
    description: &str,
) -> Result<(Uuid, Coins)> {
    if let Some((deposit, revision)) = existing {
        deposit.pickup(revision)?;
        if !mutation.actor.is_dm
            && (deposit.origin_character_id != Some(sheet.id)
                || deposit.origin_joined_at != Some(sheet.joined_at))
        {
            return Err(Problem::forbidden());
        }
        return Ok((deposit.id, deposit.coins.0));
    }
    let context = context.ok_or_else(|| Problem::bad("Indica un contesto per il deposito."))?;
    let audience = if mutation.actor.is_dm {
        Audience::Hidden
    } else {
        Audience::Campaign
    };
    let id = insert(
        tx,
        mutation,
        Some(sheet),
        name,
        context,
        description,
        audience,
        Coins::default(),
    )
    .await?;
    Ok((id, Coins::default()))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn drop_item(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheet: &mut Sheet,
    existing: Option<(&Deposit, i32)>,
    name: Option<&str>,
    context: Option<&str>,
    description: &str,
    id: Uuid,
    item_revision: i32,
    count: i64,
) -> Result<()> {
    let campaign = mutation.campaign;
    let item = item::owned(tx, campaign, sheet.id, id, item_revision).await?;
    item::authorize_transfer(mutation.actor, &item)?;
    let (deposit, _) =
        drop_target(tx, mutation, sheet, existing, name, context, description).await?;
    let new = item::move_item(tx, campaign, &item, count, item::Location::Deposit(deposit)).await?;
    if existing.is_some() {
        touched(tx, campaign, deposit).await?;
    }
    mutation
        .change(
            tx,
            sheet,
            "inventory.item_dropped",
            json!({"quantity":item.quantity}),
            json!({"itemId":new,"quantity":count}),
        )
        .await?;
    mutation.set("itemId", json!(new));
    register(mutation, tx, deposit, "inventory.deposit_item_dropped").await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn drop_coins(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheet: &mut Sheet,
    existing: Option<(&Deposit, i32)>,
    name: Option<&str>,
    context: Option<&str>,
    description: &str,
    coins: Coins,
    note: Option<&str>,
) -> Result<()> {
    let before = sheet.wallet()?;
    let after = before.pay(coins)?;
    let (deposit, balance) =
        drop_target(tx, mutation, sheet, existing, name, context, description).await?;
    update_coins(tx, mutation.campaign, deposit, balance.add(coins)?).await?;
    mutation
        .wallet(
            tx,
            sheet,
            "inventory.wallet_dropped",
            before,
            after,
            coins,
            reason(note, "Monete lasciate nel deposito")?,
        )
        .await?;
    register(mutation, tx, deposit, "inventory.deposit_coins_dropped").await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn pickup_item(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheet: &mut Sheet,
    deposit: &Deposit,
    revision: i32,
    id: Uuid,
    item_revision: i32,
    count: i64,
) -> Result<()> {
    deposit.pickup(revision)?;
    let campaign = mutation.campaign;
    let item = item_at(tx, campaign, deposit.id, id, item_revision).await?;
    let moved = item::move_item(
        tx,
        campaign,
        &item,
        count,
        item::Location::Character(sheet.id),
    )
    .await?;
    touched(tx, campaign, deposit.id).await?;
    mutation
        .change(
            tx,
            sheet,
            "inventory.item_picked_up",
            json!({}),
            json!({"itemId":moved,"quantity":count}),
        )
        .await?;
    mutation.set("itemId", json!(moved));
    register(mutation, tx, deposit.id, "inventory.deposit_item_picked_up").await
}

pub(super) async fn pickup_coins(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheet: &mut Sheet,
    deposit: &Deposit,
    revision: i32,
    coins: Coins,
    note: Option<&str>,
) -> Result<()> {
    deposit.pickup(revision)?;
    let before = sheet.wallet()?;
    let after = before.add(coins)?;
    update_coins(
        tx,
        mutation.campaign,
        deposit.id,
        deposit.coins.0.pay(coins)?,
    )
    .await?;
    mutation
        .wallet(
            tx,
            sheet,
            "inventory.wallet_picked_up",
            before,
            after,
            coins,
            reason(note, "Monete raccolte dal deposito")?,
        )
        .await?;
    register(
        mutation,
        tx,
        deposit.id,
        "inventory.deposit_coins_picked_up",
    )
    .await
}

pub(super) async fn return_contents(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    anchor: Uuid,
    sheets: &mut [Sheet],
    deposit: &Deposit,
    revision: i32,
) -> Result<()> {
    deposit.verify(revision)?;
    if !deposit.can_return(mutation.actor, super::target(sheets, anchor)?) {
        return Err(Problem::forbidden());
    }
    let origin = deposit.origin_character_id.ok_or_else(Problem::missing)?;
    let sheet = super::target_mut(sheets, origin)?;
    let campaign = mutation.campaign;
    super::object_form::require_deposit_returnable(tx, campaign, deposit.id).await?;
    let contents = item::in_deposit(tx, campaign, deposit.id).await?;
    let mut returned = Vec::new();
    for row in contents {
        returned.push(
            item::move_item(
                tx,
                campaign,
                &row,
                row.quantity,
                item::Location::Character(origin),
            )
            .await?,
        );
    }
    let accounts = audience_accounts(tx, campaign, deposit.id).await?;
    sqlx::query(
        "UPDATE grimoria.inventory_deposits SET audience='hidden',returned=true,available=false,coins='{}',
            revision=revision+1 WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign).bind(deposit.id).execute(&mut **tx).await?;
    scope(tx, campaign, deposit.id, Audience::Hidden, &[]).await?;
    if deposit.coins.0.value()? > 0 {
        let before = sheet.wallet()?;
        let after = before.add(deposit.coins.0)?;
        mutation
            .wallet(
                tx,
                sheet,
                "inventory.wallet_returned",
                before,
                after,
                deposit.coins.0,
                "Rientro del deposito".into(),
            )
            .await?;
    }
    if !returned.is_empty() {
        mutation
            .change(
                tx,
                sheet,
                "inventory.items_returned",
                json!({}),
                json!({"itemIds":returned}),
            )
            .await?;
    }
    mutation
        .private_event(
            tx,
            "inventory.deposit_returned",
            json!({"depositId":deposit.id}),
        )
        .await?;
    mutation.set("depositId", json!(deposit.id));
    notify(tx, campaign, accounts).await
}

pub(super) async fn list(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
) -> Result<Vec<Value>> {
    if !actor.is_dm && !sheet.eligible {
        return Ok(Vec::new());
    }
    let deposits: Vec<Deposit> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM grimoria.inventory_deposits d
         WHERE d.campaign_id=$1 AND NOT d.returned AND ($2 OR (
             d.audience<>'hidden' AND EXISTS (
                 SELECT FROM grimoria.inventory_deposit_access a WHERE a.deposit_id=d.id
                 AND a.character_id=$3 AND a.joined_at=$4
             )
         ))
         ORDER BY d.created_at DESC,d.id"
    )))
    .bind(campaign)
    .bind(actor.is_dm)
    .bind(sheet.id)
    .bind(sheet.joined_at)
    .fetch_all(&mut **tx)
    .await?;
    let mut views = Vec::new();
    for deposit in deposits {
        let mut contents = Vec::new();
        for row in item::in_deposit(tx, campaign, deposit.id).await? {
            contents.push(secret::view_item(tx, campaign, actor, &row).await?);
        }
        let mut view = json!({
            "id":deposit.id,"revision":deposit.revision,"name":deposit.name,"context":deposit.context,"description":deposit.description,
            "available":deposit.available,"items":contents,"coins":deposit.coins.0,
            "canReturn":deposit.can_return(actor,sheet),"createdAt":super::timestamp(deposit.created_at)?,
        });
        if actor.is_dm {
            let ids: Vec<Uuid> = sqlx::query_scalar(
                "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at)
                 FROM grimoria.inventory_deposit_access d
                 JOIN grimoria.characters c ON (c.campaign_id,c.id)=(d.campaign_id,d.character_id)
                 JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
                 JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
                 WHERE d.campaign_id=$1 AND d.deposit_id=$2 AND c.status='active'
                   AND m.revoked_at IS NULL AND m.role='player' AND m.joined_at=d.joined_at
                 ORDER BY 1",
            )
            .bind(campaign).bind(deposit.id).fetch_all(&mut **tx).await?;
            view["audience"] = json!(deposit.audience);
            view["recipientIds"] = json!(ids);
        }
        views.push(view);
    }
    Ok(views)
}
