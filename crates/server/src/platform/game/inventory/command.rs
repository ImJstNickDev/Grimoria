use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
};
use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, InventoryReward, Mutation, Problem, Result, Sheet, Tx, begin_mechanics,
    check_revision, complete, deposit, equipment, item, lock_campaign, lock_sheets, offer, package,
    people,
    policy::{self, InventoryAction},
    require_enrollment, require_module_tx, require_recipients, reserve, resolve, reward, secret,
    sheet, target, target_mut, target_rows, validate_ids,
    wallet::{Coins, Denomination, reason},
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Input {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    operation: Body,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Body {
    Inventory(Operation),
    Gear(equipment::Operation),
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Direction {
    Credit,
    Debit,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    CopySpellbookSpell {
        item_id: Uuid,
        expected_item_revision: i32,
        source_item_id: Uuid,
        expected_source_item_revision: i32,
        class: EntryRef,
        spell: EntryRef,
        completed_minutes: u32,
        confirmed: bool,
        payment: equipment::spellbook_recording::Payment,
    },
    WalletEntry {
        direction: Direction,
        coins: Coins,
        reason: String,
    },
    TransferCoins {
        recipient_id: Uuid,
        coins: Coins,
        reason: Option<String>,
    },
    ConvertCoins {
        from: Denomination,
        to: Denomination,
        quantity: i64,
        reason: Option<String>,
    },
    CorrectWallet {
        coins: Coins,
        reason: String,
    },
    Assign {
        recipient_ids: Option<Vec<Uuid>>,
        reward: InventoryReward,
    },
    CorrectItem {
        item_id: Uuid,
        expected_item_revision: i32,
        quantity: i64,
        reason: String,
    },
    OpenPackage {
        item_id: Uuid,
        expected_item_revision: i32,
        quantity: i64,
    },
    CustomizeItem {
        item_id: Uuid,
        expected_item_revision: i32,
        name: Option<String>,
        description: Option<String>,
        reason: String,
    },
    SaveDefinition {
        item_id: Uuid,
        expected_item_revision: i32,
    },
    SplitStack {
        item_id: Uuid,
        expected_item_revision: i32,
        quantity: i64,
    },
    MergeStacks {
        item_id: Uuid,
        expected_item_revision: i32,
        source_item_id: Uuid,
        expected_source_item_revision: i32,
    },
    OfferItem {
        item_id: Uuid,
        expected_item_revision: i32,
        recipient_id: Uuid,
        quantity: i64,
        reason: Option<String>,
    },
    AcceptOffer {
        offer_id: Uuid,
        expected_offer_revision: i32,
    },
    DeclineOffer {
        offer_id: Uuid,
        expected_offer_revision: i32,
    },
    CancelOffer {
        offer_id: Uuid,
        expected_offer_revision: i32,
    },
    DropItem {
        item_id: Uuid,
        expected_item_revision: i32,
        quantity: i64,
        context: Option<String>,
        name: Option<String>,
        description: Option<String>,
        deposit_id: Option<Uuid>,
        expected_deposit_revision: Option<i32>,
    },
    DropCoins {
        coins: Coins,
        context: Option<String>,
        name: Option<String>,
        description: Option<String>,
        deposit_id: Option<Uuid>,
        expected_deposit_revision: Option<i32>,
        reason: Option<String>,
    },
    PlaceItem {
        item: item::ItemInput,
        quantity: i64,
        context: String,
        name: Option<String>,
        description: Option<String>,
    },
    CreateDeposit {
        name: Option<String>,
        context: String,
        description: Option<String>,
        #[serde(default)]
        items: Vec<deposit::NewItem>,
        #[serde(default)]
        coins: Coins,
    },
    ConfigureDeposit {
        deposit_id: Uuid,
        expected_deposit_revision: i32,
        audience: deposit::Audience,
        #[serde(default)]
        recipient_ids: Vec<Uuid>,
        available: bool,
        name: Option<String>,
        context: Option<String>,
        description: Option<String>,
    },
    AddDepositItem {
        deposit_id: Uuid,
        expected_deposit_revision: i32,
        item: item::ItemInput,
        quantity: i64,
    },
    RemoveDepositItem {
        deposit_id: Uuid,
        expected_deposit_revision: i32,
        item_id: Uuid,
        expected_item_revision: i32,
        quantity: i64,
        reason: Option<String>,
    },
    AdjustDepositCoins {
        deposit_id: Uuid,
        expected_deposit_revision: i32,
        coins: Coins,
        direction: Option<Direction>,
        reason: Option<String>,
    },
    PickupItem {
        deposit_id: Uuid,
        expected_deposit_revision: i32,
        item_id: Uuid,
        expected_item_revision: i32,
        quantity: i64,
    },
    PickupCoins {
        deposit_id: Uuid,
        expected_deposit_revision: i32,
        coins: Coins,
        reason: Option<String>,
    },
    ReturnDeposit {
        deposit_id: Uuid,
        expected_deposit_revision: i32,
    },
    RevealProperty {
        item_id: Uuid,
        expected_item_revision: i32,
        property_id: Uuid,
        recipient_id: Uuid,
        revealed: bool,
    },
}

impl Operation {
    fn action(&self) -> Option<InventoryAction> {
        match self {
            Self::WalletEntry {
                direction: Direction::Debit,
                ..
            }
            | Self::ConvertCoins { .. } => Some(InventoryAction::Wallet),
            Self::TransferCoins { .. } => Some(InventoryAction::TransferCoins),
            Self::OpenPackage { .. } => Some(InventoryAction::Use),
            Self::OfferItem { .. }
            | Self::AcceptOffer { .. }
            | Self::DeclineOffer { .. }
            | Self::CancelOffer { .. }
            | Self::SplitStack { .. }
            | Self::MergeStacks { .. } => Some(InventoryAction::Offer),
            Self::DropItem { .. } | Self::DropCoins { .. } => Some(InventoryAction::Drop),
            Self::PickupItem { .. } | Self::PickupCoins { .. } | Self::ReturnDeposit { .. } => {
                Some(InventoryAction::Pickup)
            }
            _ => None,
        }
    }

    fn offered(&self) -> Option<(Uuid, i32, offer::Response)> {
        match self {
            Self::AcceptOffer {
                offer_id,
                expected_offer_revision,
            } => Some((*offer_id, *expected_offer_revision, offer::Response::Accept)),
            Self::DeclineOffer {
                offer_id,
                expected_offer_revision,
            } => Some((
                *offer_id,
                *expected_offer_revision,
                offer::Response::Decline,
            )),
            Self::CancelOffer {
                offer_id,
                expected_offer_revision,
            } => Some((*offer_id, *expected_offer_revision, offer::Response::Cancel)),
            _ => None,
        }
    }

    fn deposit(&self) -> Option<Uuid> {
        match self {
            Self::ConfigureDeposit { deposit_id, .. }
            | Self::AddDepositItem { deposit_id, .. }
            | Self::RemoveDepositItem { deposit_id, .. }
            | Self::AdjustDepositCoins { deposit_id, .. }
            | Self::PickupItem { deposit_id, .. }
            | Self::PickupCoins { deposit_id, .. }
            | Self::ReturnDeposit { deposit_id, .. } => Some(*deposit_id),
            Self::DropItem { deposit_id, .. } | Self::DropCoins { deposit_id, .. } => *deposit_id,
            _ => None,
        }
    }
}

pub(super) fn can_record_spellbook(
    actor: &GameActor,
    sheet: &Sheet,
    permissions: &policy::Effective,
) -> bool {
    sheet.active
        && sheet.alive
        && (actor.is_dm
            || actor.account_id == sheet.account_id
                && permissions.inventory[&InventoryAction::Wallet]
                && permissions.inventory[&InventoryAction::Use])
}

pub(super) async fn commit(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Input>, JsonRejection>,
) -> Result<Json<Value>> {
    execute(&pool, &headers, campaign, character, input, false).await
}

pub(super) async fn preflight(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Input>, JsonRejection>,
) -> Result<Json<Value>> {
    execute(&pool, &headers, campaign, character, input, true).await
}

async fn execute(
    pool: &PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
    character: Uuid,
    input: std::result::Result<Json<Input>, JsonRejection>,
    preview: bool,
) -> Result<Json<Value>> {
    let Json(input) =
        input.map_err(|_| Problem::bad("Controlla i dati del comando di inventario."))?;
    if !preview {
        crate::platform::runtime_timing::command("received", input.command_id, None);
    }
    let (mut tx, actor) = begin_mechanics(pool, headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let anchor = sheet(&mut tx, campaign, character, &actor).await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let permissions = policy::effective(&mut tx, campaign, &actor, &anchor.access()).await?;
    if permissions.session_id != input.expected_session_id {
        super::super::require_session(&mut tx, campaign, input.expected_session_id).await?;
    }
    let action = match &input.operation {
        Body::Inventory(op) => op.action(),
        Body::Gear(op) => Some(op.action()),
    };
    let allowed = |policy: &policy::Effective, sheet: &Sheet| {
        if let Body::Inventory(Operation::CopySpellbookSpell { payment, .. }) = &input.operation {
            return can_record_spellbook(&actor, sheet, policy)
                && (actor.is_dm
                    || matches!(payment, equipment::spellbook_recording::Payment::Wallet));
        }
        if actor.is_dm {
            sheet.active && sheet.alive
        } else {
            action.is_some_and(|action| policy.inventory[&action])
        }
    };
    if !allowed(&permissions, &anchor) {
        return Err(Problem::forbidden());
    }
    if matches!(
        input.operation,
        Body::Gear(
            equipment::Operation::Attune { .. } | equipment::Operation::AttestItemCurse { .. }
        )
    ) {
        super::super::concentration::lock(&mut tx, campaign).await?;
    }
    lock_campaign(&mut tx, campaign, true).await?;
    let mut combat = if matches!(
        input.operation,
        Body::Gear(equipment::Operation::InvokeItemEffect { .. })
    ) {
        crate::platform::combat::AbilityCombat::read(&mut tx, campaign, character, &actor, true)
            .await?
    } else {
        None
    };
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let fingerprint = (character, actor.is_dm, &input);
    if let Some(result) = super::super::receipt::replay(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "inventory.command",
        &fingerprint,
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(result));
    }
    let participants =
        Participants::prepare(&mut tx, campaign, &actor, &anchor, &input.operation).await?;
    let mut sheets = lock_sheets(&mut tx, campaign, &participants.sheets).await?;
    let anchor = target(&sheets, character)?;
    let permissions = policy::effective(&mut tx, campaign, &actor, &anchor.access()).await?;
    if !allowed(&permissions, anchor) {
        return Err(Problem::forbidden());
    }
    if let Some(result) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "inventory.command",
        &fingerprint,
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(result));
    }
    check_revision(input.expected_revision, anchor.revision)?;
    require_recipients(&sheets, &participants.recipients)?;
    equipment::seed(&mut tx, campaign, character, &anchor.state, &anchor.build).await?;
    let mut mutation = Mutation::new(campaign, &actor, meta, permissions.session_id);
    match &input.operation {
        Body::Inventory(op) => {
            apply(
                &mut tx,
                &mut mutation,
                &mut sheets,
                character,
                op,
                &participants,
                preview,
            )
            .await?
        }
        Body::Gear(op) => {
            let sheet = target_mut(&mut sheets, character)?;
            let (before, after) = equipment::apply(
                &mut tx,
                campaign,
                &actor,
                sheet,
                op,
                permissions.session_id,
                combat.as_mut(),
            )
            .await?;
            mutation
                .change(&mut tx, sheet, op.event_kind(), before, after)
                .await?;
        }
    }
    let anchor = target(&sheets, character)?;
    let revision = Some(anchor.revision);
    let result = mutation.result(Some(anchor), preview);
    if preview {
        tx.rollback().await?;
    } else {
        complete(&mut tx, campaign, &actor, &meta, &result).await?;
        crate::platform::runtime_timing::command("commit_started", meta.command_id, revision);
        tx.commit().await?;
        crate::platform::runtime_timing::command("committed", meta.command_id, revision);
    }
    Ok(Json(result))
}

struct Participants {
    sheets: Vec<Uuid>,
    recipients: Vec<Uuid>,
    offer: Option<offer::Offer>,
    deposit: Option<deposit::Deposit>,
}

impl Participants {
    async fn prepare(
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &GameActor,
        anchor: &Sheet,
        body: &Body,
    ) -> Result<Self> {
        let mut deps = Self {
            sheets: vec![anchor.id],
            recipients: Vec::new(),
            offer: None,
            deposit: None,
        };
        let Body::Inventory(operation) = body else {
            return Ok(deps);
        };
        match operation {
            Operation::Assign { recipient_ids, .. } => {
                if let Some(tokens) = recipient_ids {
                    deps.resolve(tx, campaign, tokens).await?;
                } else {
                    deps.recipients = vec![anchor.id];
                }
            }
            Operation::TransferCoins { recipient_id, .. }
            | Operation::OfferItem { recipient_id, .. }
            | Operation::RevealProperty { recipient_id, .. } => {
                deps.resolve(tx, campaign, &[*recipient_id]).await?;
            }
            Operation::ConfigureDeposit { recipient_ids, .. } if !recipient_ids.is_empty() => {
                deps.resolve(tx, campaign, recipient_ids).await?;
            }
            _ => {}
        }
        deps.sheets.extend(&deps.recipients);
        if let Some((id, _, response)) = operation.offered() {
            let offer = offer::lookup(tx, campaign, anchor, response, id).await?;
            deps.sheets
                .extend([offer.sender_character_id, offer.recipient_character_id]);
            deps.offer = Some(offer);
        }
        if let Some(id) = operation.deposit() {
            let deposit = deposit::lookup(tx, campaign, actor, anchor, id).await?;
            if matches!(operation, Operation::ReturnDeposit { .. }) {
                deps.sheets.extend(deposit.origin_character_id);
            }
            deps.deposit = Some(deposit);
        }
        deps.sheets.sort_unstable();
        deps.sheets.dedup();
        Ok(deps)
    }

    async fn resolve(&mut self, tx: &mut Tx<'_>, campaign: Uuid, tokens: &[Uuid]) -> Result<()> {
        validate_ids(tokens)?;
        let rows = target_rows(tx, campaign).await?;
        self.recipients = tokens
            .iter()
            .map(|token| resolve(&rows, *token))
            .collect::<Result<_>>()?;
        Ok(())
    }

    fn deposit(&self) -> Result<&deposit::Deposit> {
        self.deposit.as_ref().ok_or_else(Problem::missing)
    }

    fn drop_target(&self, revision: Option<i32>) -> Result<Option<(&deposit::Deposit, i32)>> {
        match (self.deposit.as_ref(), revision) {
            (Some(deposit), Some(revision)) => Ok(Some((deposit, revision))),
            (None, None) => Ok(None),
            _ => Err(Problem::bad("Manca la revisione del deposito.")),
        }
    }
}

async fn apply(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    sheets: &mut [Sheet],
    anchor: Uuid,
    operation: &Operation,
    deps: &Participants,
    preview: bool,
) -> Result<()> {
    let campaign = mutation.campaign;
    if let Some((_, revision, response)) = operation.offered() {
        let offer = deps.offer.as_ref().ok_or_else(Problem::missing)?;
        return offer::respond(tx, mutation, sheets, offer, response, revision).await;
    }
    let subject = &target(sheets, anchor)?.state;
    let physical = match operation {
        Operation::OpenPackage { item_id, .. }
        | Operation::SplitStack { item_id, .. }
        | Operation::OfferItem { item_id, .. }
        | Operation::DropItem { item_id, .. } => [Some(*item_id), None],
        Operation::MergeStacks {
            item_id,
            source_item_id,
            ..
        } => [Some(*item_id), Some(*source_item_id)],
        _ => [None, None],
    };
    for id in physical.into_iter().flatten() {
        if !super::super::transformation::equipment_available(subject, Some(id))? {
            return Err(Problem::conflict("L’oggetto è fuso con la forma corrente."));
        }
    }
    if matches!(
        operation,
        Operation::TransferCoins { .. }
            | Operation::ConvertCoins { .. }
            | Operation::DropCoins { .. }
    ) {
        super::super::transformation::require_equipment_available(subject)?;
    }
    match operation {
        Operation::OpenPackage {
            item_id,
            expected_item_revision,
            quantity,
        } => {
            let package =
                item::owned(tx, campaign, anchor, *item_id, *expected_item_revision).await?;
            let (before, after) =
                package::open(tx, mutation, &package, anchor, *quantity, preview).await?;
            mutation
                .change(
                    tx,
                    target_mut(sheets, anchor)?,
                    "inventory.package_opened",
                    before,
                    after,
                )
                .await?;
        }
        Operation::CopySpellbookSpell {
            item_id,
            expected_item_revision,
            source_item_id,
            expected_source_item_revision,
            class,
            spell,
            completed_minutes,
            confirmed,
            payment,
        } => {
            let item = item::owned(tx, campaign, anchor, *item_id, *expected_item_revision).await?;
            let source = item::owned(
                tx,
                campaign,
                anchor,
                *source_item_id,
                *expected_source_item_revision,
            )
            .await?;
            let sheet = target_mut(sheets, anchor)?;
            let copied = equipment::spellbook_recording::copy(
                tx,
                campaign,
                mutation.actor,
                sheet,
                equipment::spellbook_recording::Request {
                    item: &item,
                    source: &source,
                    class,
                    spell,
                    completed_minutes: *completed_minutes,
                    confirmed: *confirmed,
                    payment,
                },
            )
            .await?;
            if let Some(amount) = copied.wallet_cost {
                let before = sheet.wallet()?;
                mutation
                    .wallet(
                        tx,
                        sheet,
                        "inventory.wallet_debited",
                        before,
                        before.pay(amount)?,
                        amount,
                        "Trascrizione nel grimorio".into(),
                    )
                    .await?;
            }
            mutation.change(tx, sheet, "inventory.spellbook_spell_copied",
                json!({"itemId":item.id,"itemRevision":item.revision}),
                json!({"itemId":item.id,"itemRevision":copied.item_revision,"_dmDetails":copied.details}),
            ).await?;
            if preview && let Some(change) = mutation.changes.last_mut() {
                change["after"]["copyQuote"] = copied.quote;
            }
        }
        Operation::WalletEntry {
            direction,
            coins,
            reason: note,
        } => {
            coins.amount()?;
            let sheet = target_mut(sheets, anchor)?;
            let before = sheet.wallet()?;
            let (after, kind) = match direction {
                Direction::Credit => (before.add(*coins)?, "inventory.wallet_credited"),
                Direction::Debit => (before.pay(*coins)?, "inventory.wallet_debited"),
            };
            mutation
                .wallet(
                    tx,
                    sheet,
                    kind,
                    before,
                    after,
                    *coins,
                    reason(Some(note), "")?,
                )
                .await?;
        }
        Operation::TransferCoins {
            coins,
            reason: note,
            ..
        } => {
            let recipient = deps.recipients[0];
            if recipient == anchor {
                return Err(Problem::bad("Scegli un altro personaggio."));
            }
            let before = target(sheets, anchor)?.wallet()?;
            let payer = before.pay(*coins)?;
            let destination = target(sheets, recipient)?.wallet()?;
            let receiver = destination.add(*coins)?;
            let reason = reason(note.as_deref(), "Trasferimento di valuta")?;
            mutation
                .wallet(
                    tx,
                    target_mut(sheets, anchor)?,
                    "inventory.wallet_transferred_out",
                    before,
                    payer,
                    *coins,
                    reason.clone(),
                )
                .await?;
            mutation
                .wallet(
                    tx,
                    target_mut(sheets, recipient)?,
                    "inventory.wallet_transferred_in",
                    destination,
                    receiver,
                    *coins,
                    reason,
                )
                .await?;
        }
        Operation::ConvertCoins {
            from,
            to,
            quantity,
            reason: note,
        } => {
            let sheet = target_mut(sheets, anchor)?;
            let before = sheet.wallet()?;
            let (after, converted) = before.exchange(*from, *to, *quantity)?;
            mutation
                .wallet(
                    tx,
                    sheet,
                    "inventory.wallet_converted",
                    before,
                    after,
                    converted,
                    reason(note.as_deref(), "Cambio di monete")?,
                )
                .await?;
        }
        Operation::CorrectWallet {
            coins,
            reason: note,
        } => {
            let sheet = target_mut(sheets, anchor)?;
            let before = sheet.wallet()?;
            let amount = Coins::from_value((coins.value()? - before.value()?).abs());
            mutation
                .wallet(
                    tx,
                    sheet,
                    "inventory.wallet_corrected",
                    before,
                    *coins,
                    amount,
                    reason(Some(note), "")?,
                )
                .await?;
        }
        Operation::Assign { reward: input, .. } => {
            if preview {
                let rows = target_rows(tx, campaign).await?;
                let (_, names) = people(tx, campaign, mutation.actor, &rows).await?;
                mutation.allocations = input.distribute(&deps.recipients)?.into_iter().map(|(id,allocation)| {
                    json!({"recipientId":rows.iter().find(|row|row.character==id).map(|row|row.token),
                        "name":names.get(&id),"reward":allocation})
                }).collect();
            }
            reward::grant(tx, mutation, sheets, &deps.recipients, input).await?;
        }
        Operation::CorrectItem {
            item_id,
            expected_item_revision,
            quantity: requested,
            reason: note,
        } => {
            if !(0..=super::wallet::MAX_TOTAL).contains(requested) {
                return Err(Problem::bad("Controlla la quantità corretta."));
            }
            let item = item::owned(tx, campaign, anchor, *item_id, *expected_item_revision).await?;
            if *requested > 1 && equipment::requires_instance(&item.definition, &item.runtime) {
                return Err(Problem::bad(
                    "Questa definizione richiede esemplari distinti.",
                ));
            }
            item::set_quantity(tx, campaign, &item, *requested).await?;
            mutation
                .change(
                    tx,
                    target_mut(sheets, anchor)?,
                    "inventory.item_corrected",
                    json!({"quantity":item.quantity}),
                    json!({"itemId":item.id,"quantity":requested,"reason":reason(Some(note),"")?}),
                )
                .await?;
        }
        Operation::CustomizeItem {
            item_id,
            expected_item_revision,
            name,
            description,
            reason: note,
        } => {
            let item = item::owned(tx, campaign, anchor, *item_id, *expected_item_revision).await?;
            item::customize(tx, campaign, &item, name.as_deref(), description.as_deref()).await?;
            mutation
                .change(
                    tx,
                    target_mut(sheets, anchor)?,
                    "inventory.item_customized",
                    json!({}),
                    json!({"itemId":item.id,"reason":reason(Some(note),"")?}),
                )
                .await?;
        }
        Operation::SaveDefinition {
            item_id,
            expected_item_revision,
        } => {
            let item = item::owned(tx, campaign, anchor, *item_id, *expected_item_revision).await?;
            let publication =
                item::save_definition(tx, campaign, mutation.actor, anchor, &item).await?;
            mutation.set("reference", publication["reference"].clone());
            mutation.set("created", publication["created"].clone());
            mutation
                .change(
                    tx,
                    target_mut(sheets, anchor)?,
                    "inventory.definition_saved",
                    json!({}),
                    json!({"itemId":item.id}),
                )
                .await?;
        }
        Operation::SplitStack {
            item_id,
            expected_item_revision,
            quantity,
        } => {
            let item = item::owned(tx, campaign, anchor, *item_id, *expected_item_revision).await?;
            if *quantity >= item.quantity {
                return Err(Problem::bad(
                    "Sposta una parte della pila in un nuovo esemplare.",
                ));
            }
            let id = item::move_item(
                tx,
                campaign,
                &item,
                *quantity,
                item::Location::Character(anchor),
            )
            .await?;
            mutation.set("itemId", json!(id));
            mutation.change(tx,target_mut(sheets,anchor)?,"inventory.stack_split",json!({"quantity":item.quantity}),
                json!({"itemId":item.id,"quantity":item.quantity-quantity,"splitItemId":id,"splitQuantity":quantity})).await?;
        }
        Operation::MergeStacks {
            item_id,
            expected_item_revision,
            source_item_id,
            expected_source_item_revision,
        } => {
            let to = item::owned(tx, campaign, anchor, *item_id, *expected_item_revision).await?;
            let from = item::owned(
                tx,
                campaign,
                anchor,
                *source_item_id,
                *expected_source_item_revision,
            )
            .await?;
            let quantity = item::merge(tx, campaign, &to, &from).await?;
            mutation
                .change(
                    tx,
                    target_mut(sheets, anchor)?,
                    "inventory.stacks_merged",
                    json!({"quantity":to.quantity}),
                    json!({"itemId":to.id,"quantity":quantity}),
                )
                .await?;
        }
        Operation::OfferItem {
            item_id,
            expected_item_revision,
            quantity,
            reason,
            ..
        } => {
            offer::create(
                tx,
                mutation,
                sheets,
                anchor,
                deps.recipients[0],
                *item_id,
                *expected_item_revision,
                *quantity,
                reason.as_deref(),
            )
            .await?;
        }
        Operation::DropItem {
            item_id,
            expected_item_revision,
            quantity,
            context,
            name,
            description,
            expected_deposit_revision,
            ..
        } => {
            deposit::drop_item(
                tx,
                mutation,
                target_mut(sheets, anchor)?,
                deps.drop_target(*expected_deposit_revision)?,
                name.as_deref(),
                context.as_deref(),
                description.as_deref().unwrap_or_default(),
                *item_id,
                *expected_item_revision,
                *quantity,
            )
            .await?
        }
        Operation::DropCoins {
            coins,
            context,
            name,
            description,
            expected_deposit_revision,
            reason,
            ..
        } => {
            deposit::drop_coins(
                tx,
                mutation,
                target_mut(sheets, anchor)?,
                deps.drop_target(*expected_deposit_revision)?,
                name.as_deref(),
                context.as_deref(),
                description.as_deref().unwrap_or_default(),
                *coins,
                reason.as_deref(),
            )
            .await?;
        }
        Operation::PlaceItem {
            item,
            quantity,
            context,
            name,
            description,
        } => {
            let entry = deposit::NewItem {
                item: item.clone(),
                quantity: *quantity,
            };
            deposit::create(
                tx,
                mutation,
                name.as_deref(),
                context,
                description.as_deref().unwrap_or_default(),
                &[entry],
                Coins::default(),
            )
            .await?;
        }
        Operation::CreateDeposit {
            name,
            context,
            description,
            items,
            coins,
        } => {
            deposit::create(
                tx,
                mutation,
                name.as_deref(),
                context,
                description.as_deref().unwrap_or_default(),
                items,
                *coins,
            )
            .await?;
        }
        Operation::ConfigureDeposit {
            expected_deposit_revision,
            audience,
            available,
            name,
            context,
            description,
            ..
        } => {
            deposit::configure(
                tx,
                mutation,
                deps.deposit()?,
                *expected_deposit_revision,
                deposit::Configuration {
                    audience: *audience,
                    recipients: &deps.recipients,
                    available: *available,
                    name: name.as_deref(),
                    context: context.as_deref(),
                    description: description.as_deref(),
                },
            )
            .await?;
        }
        Operation::AddDepositItem {
            expected_deposit_revision,
            item,
            quantity,
            ..
        } => {
            deposit::add(
                tx,
                mutation,
                deps.deposit()?,
                *expected_deposit_revision,
                &deposit::NewItem {
                    item: item.clone(),
                    quantity: *quantity,
                },
            )
            .await?;
        }
        Operation::RemoveDepositItem {
            expected_deposit_revision,
            item_id,
            expected_item_revision,
            quantity,
            reason,
            ..
        } => {
            deposit::remove(
                tx,
                mutation,
                deps.deposit()?,
                *expected_deposit_revision,
                *item_id,
                *expected_item_revision,
                *quantity,
                reason.as_deref(),
            )
            .await?;
        }
        Operation::AdjustDepositCoins {
            expected_deposit_revision,
            coins,
            direction,
            reason,
            ..
        } => {
            deposit::adjust_coins(
                tx,
                mutation,
                deps.deposit()?,
                *expected_deposit_revision,
                *coins,
                *direction,
                reason.as_deref(),
            )
            .await?;
        }
        Operation::PickupItem {
            expected_deposit_revision,
            item_id,
            expected_item_revision,
            quantity,
            ..
        } => {
            deposit::pickup_item(
                tx,
                mutation,
                target_mut(sheets, anchor)?,
                deps.deposit()?,
                *expected_deposit_revision,
                *item_id,
                *expected_item_revision,
                *quantity,
            )
            .await?;
        }
        Operation::PickupCoins {
            expected_deposit_revision,
            coins,
            reason,
            ..
        } => {
            deposit::pickup_coins(
                tx,
                mutation,
                target_mut(sheets, anchor)?,
                deps.deposit()?,
                *expected_deposit_revision,
                *coins,
                reason.as_deref(),
            )
            .await?;
        }
        Operation::ReturnDeposit {
            expected_deposit_revision,
            ..
        } => {
            deposit::return_contents(
                tx,
                mutation,
                anchor,
                sheets,
                deps.deposit()?,
                *expected_deposit_revision,
            )
            .await?;
        }
        Operation::RevealProperty {
            item_id,
            expected_item_revision,
            property_id,
            revealed,
            ..
        } => {
            let item = item::load(tx, campaign, *item_id).await?;
            item.matches(*expected_item_revision)?;
            let property = secret::find(&item, *property_id)?;
            secret::change(
                tx,
                mutation,
                &item,
                &property,
                target_mut(sheets, deps.recipients[0])?,
                *revealed,
            )
            .await?;
        }
        Operation::AcceptOffer { .. }
        | Operation::DeclineOffer { .. }
        | Operation::CancelOffer { .. } => return Err(Problem::internal()),
    }
    Ok(())
}
