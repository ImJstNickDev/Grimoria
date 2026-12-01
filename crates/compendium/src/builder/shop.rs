use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use super::{Catalog, CatalogEntry, Diagnostic, EntryRef, choices::is_equipment};

const MAX_COPPER: u64 = (1 << 53) - 1;
const MAX_PURCHASE_LINES: usize = 100;
const MAX_PURCHASE_QUANTITY: u64 = 1000;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Coin {
    Cp,
    Sp,
    Ep,
    Gp,
    Pp,
}

impl Coin {
    const DESCENDING: [Self; 5] = [Self::Pp, Self::Gp, Self::Ep, Self::Sp, Self::Cp];

    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::DESCENDING
            .into_iter()
            .find(|coin| coin.symbol().eq_ignore_ascii_case(symbol))
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Cp => "cp",
            Self::Sp => "sp",
            Self::Ep => "ep",
            Self::Gp => "gp",
            Self::Pp => "pp",
        }
    }

    const fn copper(self) -> u64 {
        match self {
            Self::Cp => 1,
            Self::Sp => 10,
            Self::Ep => 50,
            Self::Gp => 100,
            Self::Pp => 1000,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PurchaseInput {
    pub entry: EntryRef,
    pub quantity: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopPrice {
    pub amount: Number,
    pub currency: Coin,
    pub original_amount: String,
    pub lot_copper: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantity_step: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopPurchase {
    pub entry: EntryRef,
    pub name: String,
    pub quantity: u64,
    pub price: ShopPrice,
    pub total_copper: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopItem {
    pub entry: EntryRef,
    pub name: String,
    pub quantity: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopSource {
    pub source: EntryRef,
    pub items: Vec<ShopItem>,
    pub coins: BTreeMap<Coin, u64>,
    pub copper: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shop {
    pub sources: Vec<ShopSource>,
    pub budget_copper: u64,
    pub spent_copper: u64,
    pub remaining_copper: i64,
    pub coins: BTreeMap<Coin, u64>,
    pub purchases: Vec<ShopPurchase>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub currency_references: BTreeSet<EntryRef>,
    #[serde(skip)]
    pub granted_coins: BTreeSet<EntryRef>,
}

pub(super) type StartingGrant<'a> = (&'a EntryRef, &'a CatalogEntry, u64);

fn total(coins: &BTreeMap<Coin, u64>) -> Option<u64> {
    coins.iter().try_fold(0u64, |sum, (coin, count)| {
        sum.checked_add(coin.copper().checked_mul(*count)?)
            .filter(|sum| *sum <= MAX_COPPER)
    })
}

fn add_quantity(count: &mut u64, quantity: u64, issues: &mut Vec<Diagnostic>) {
    match count.checked_add(quantity).filter(|sum| *sum <= MAX_COPPER) {
        Some(sum) => *count = sum,
        None => issues.push(shop_issue(
            "/purchases",
            "starting_gear_overflow",
            "La dotazione iniziale supera il limite rappresentabile.",
        )),
    }
}

fn grouped_grants(
    catalog: &Catalog<'_>,
    grants: &[StartingGrant<'_>],
    notes: &[(&EntryRef, String)],
    shop: &mut Shop,
    issues: &mut Vec<Diagnostic>,
) -> Vec<ShopSource> {
    let mut groups = BTreeMap::<_, (BTreeMap<_, u64>, BTreeMap<_, u64>, BTreeSet<_>)>::new();
    for (source, entry, quantity) in grants.iter().copied() {
        if !is_equipment(&entry.kind) && entry.kind != "currency" {
            continue;
        }
        let (items, coins, _) = groups.entry(source).or_default();
        let count = if let Some((coin, exchange)) = currency(catalog, entry) {
            shop.granted_coins.insert(entry.reference.clone());
            record_currency(&mut shop.currency_references, &entry.reference, exchange);
            coins.entry(coin).or_default()
        } else {
            items.entry((&entry.reference, &entry.name)).or_default()
        };
        add_quantity(count, quantity, issues);
    }
    for (source, note) in notes {
        groups.entry(source).or_default().2.insert(note.clone());
    }
    groups
        .into_iter()
        .map(|(source, (items, coins, notes))| ShopSource {
            source: source.clone(),
            items: items
                .into_iter()
                .map(|((entry, name), quantity)| ShopItem {
                    entry: entry.clone(),
                    name: name.clone(),
                    quantity,
                })
                .collect(),
            copper: total(&coins),
            coins,
            notes: notes.into_iter().collect(),
        })
        .collect()
}

fn amount_text(amount: &Value) -> Option<Cow<'_, str>> {
    // The server supplies the exact catalog decimal as a string. In-memory
    // catalogs may also carry a serde_json number from a parsed pack.
    amount.as_str().map(Cow::Borrowed).or_else(|| {
        amount
            .as_number()
            .map(|number| Cow::Owned(number.to_string()))
    })
}

fn gcd(mut left: u128, mut right: u128) -> u128 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

fn copper(amount: &str, coin: Coin) -> Option<(u128, u128)> {
    let (mantissa, exponent) = match amount.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
        None => (amount, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let fraction = fraction.trim_end_matches('0');
    let scale = i32::try_from(fraction.len()).ok()?.checked_sub(exponent)?;
    let mut numerator = format!("{whole}{fraction}")
        .parse::<u128>()
        .ok()?
        .checked_mul(u128::from(coin.copper()))?;
    let denominator = if scale >= 0 {
        10u128.checked_pow(scale as u32)?
    } else {
        numerator = numerator.checked_mul(10u128.checked_pow(scale.unsigned_abs())?)?;
        1
    };
    let divisor = gcd(numerator, denominator);
    Some((numerator / divisor, denominator / divisor))
}

fn currency_symbol(entry: &CatalogEntry) -> Option<Coin> {
    if entry.kind != "currency" {
        return None;
    }
    Coin::from_symbol(entry.data.get("symbol")?.as_str()?)
}

pub(super) fn currency<'a>(
    catalog: &Catalog<'a>,
    entry: &CatalogEntry,
) -> Option<(Coin, Option<&'a EntryRef>)> {
    let coin = currency_symbol(entry)?;
    if let Some(exchange) = entry.data.get("exchange") {
        let target = exchange.pointer("/currency/target")?.as_str()?;
        let target = catalog
            .target(&entry.reference, target)
            .filter(|target| target.selectable || !entry.selectable)?;
        let amount = amount_text(exchange.get("amount")?)?;
        let exact = copper(&amount, currency_symbol(target)?)?;
        return (exact == (u128::from(coin.copper()), 1))
            .then_some((coin, Some(&target.reference)));
    }
    Some((coin, None))
}

pub(super) fn standard_coins(catalog: &Catalog<'_>) -> BTreeMap<EntryRef, Coin> {
    catalog
        .entries()
        .filter_map(|entry| {
            let (coin, _) = currency(catalog, entry)?;
            Some((entry.reference.clone(), coin))
        })
        .collect()
}

fn record_currency(
    refs: &mut BTreeSet<EntryRef>,
    denomination: &EntryRef,
    exchange: Option<&EntryRef>,
) {
    refs.insert(denomination.clone());
    refs.extend(exchange.cloned());
}

fn price<'a>(
    catalog: &Catalog<'a>,
    item: &CatalogEntry,
) -> Option<(ShopPrice, u128, &'a EntryRef, Option<&'a EntryRef>)> {
    let amount = amount_text(item.data.pointer("/cost/amount")?)?;
    let target = item.data.pointer("/cost/currency/target")?.as_str()?;
    let denomination = catalog
        .target(&item.reference, target)
        .filter(|row| row.selectable)?;
    let (currency, exchange) = currency(catalog, denomination)?;
    let (numerator, step) = copper(&amount, currency)?;
    let step = u64::try_from(step)
        .ok()
        .filter(|step| *step <= MAX_PURCHASE_QUANTITY)?;
    if numerator > u128::from(MAX_COPPER) {
        return None;
    }
    let price = ShopPrice {
        amount: amount.parse().ok()?,
        currency,
        original_amount: amount.into_owned(),
        lot_copper: numerator as u64,
        quantity_step: (step > 1).then_some(step),
    };
    Some((price, numerator, &denomination.reference, exchange))
}

fn pay(coins: &mut BTreeMap<Coin, u64>, mut remaining: u64) {
    for coin in Coin::DESCENDING {
        if let Some(amount) = coins.get_mut(&coin) {
            let count = (remaining / coin.copper()).min(*amount);
            *amount -= count;
            remaining -= count * coin.copper();
        }
    }
    if remaining > 0 {
        // If the budget covered the purchase, an unused larger coin can pay
        // for the last part. Change uses the fewest standard coins.
        for coin in Coin::DESCENDING.into_iter().rev() {
            if let Some(count) = coins.get_mut(&coin).filter(|count| **count > 0) {
                *count -= 1;
                let mut change = coin.copper() - remaining;
                for denomination in Coin::DESCENDING {
                    let amount = change / denomination.copper();
                    if amount > 0 {
                        *coins.entry(denomination).or_default() += amount;
                        change %= denomination.copper();
                    }
                }
                break;
            }
        }
    }
    coins.retain(|_, count| *count > 0);
}

fn shop_issue(path: &str, code: &str, message: &str) -> Diagnostic {
    Diagnostic::new(path, code, message)
}

impl Shop {
    pub(super) fn evaluate(
        catalog: &Catalog<'_>,
        grants: &[StartingGrant<'_>],
        notes: &[(&EntryRef, String)],
        purchases: &[PurchaseInput],
        issues: &mut Vec<Diagnostic>,
    ) -> Self {
        let mut shop = Self::default();
        shop.sources = grouped_grants(catalog, grants, notes, &mut shop, issues);
        for source in &shop.sources {
            for (coin, quantity) in &source.coins {
                add_quantity(shop.coins.entry(*coin).or_default(), *quantity, issues);
            }
        }
        match total(&shop.coins) {
            Some(total) => shop.budget_copper = total,
            None => issues.push(shop_issue(
                "/purchases",
                "purchase_overflow",
                "I fondi iniziali superano il limite rappresentabile.",
            )),
        }
        if purchases.len() > MAX_PURCHASE_LINES {
            issues.push(shop_issue(
                "/purchases",
                "purchase_lines",
                "Puoi acquistare al massimo 100 articoli diversi.",
            ));
        }
        let mut seen = BTreeSet::new();
        for (index, purchase) in purchases.iter().take(MAX_PURCHASE_LINES).enumerate() {
            let path = format!("/purchases/{index}");
            if !seen.insert(&purchase.entry) {
                issues.push(shop_issue(
                    &path,
                    "duplicate_purchase",
                    "Indica una sola quantità per articolo.",
                ));
                continue;
            }
            if !(1..=MAX_PURCHASE_QUANTITY).contains(&purchase.quantity) {
                issues.push(shop_issue(
                    &path,
                    "purchase_quantity",
                    "La quantità deve essere compresa tra 1 e 1000.",
                ));
                continue;
            }
            let Some(item) = catalog
                .get(&purchase.entry)
                .filter(|row| row.selectable && is_equipment(&row.kind))
            else {
                issues.push(shop_issue(
                    &path,
                    "reference_unavailable",
                    "Articolo di catalogo non disponibile.",
                ));
                continue;
            };
            let Some((price, numerator, denomination, exchange)) = price(catalog, item) else {
                issues.push(shop_issue(
                    &path,
                    "purchase_price",
                    "L’articolo non ha un prezzo utilizzabile in monete standard.",
                ));
                continue;
            };
            let step = price.quantity_step.unwrap_or(1);
            if !purchase.quantity.is_multiple_of(step) {
                issues.push(shop_issue(
                    &path,
                    "purchase_fraction",
                    "Scegli una quantità il cui prezzo totale si possa pagare in monete intere.",
                ));
                continue;
            }
            let line_total = u64::try_from(numerator * u128::from(purchase.quantity / step));
            let spent = line_total
                .as_ref()
                .ok()
                .and_then(|line_total| shop.spent_copper.checked_add(*line_total));
            let (Ok(line_total), Some(spent)) =
                (line_total, spent.filter(|spent| *spent <= MAX_COPPER))
            else {
                issues.push(shop_issue(
                    &path,
                    "purchase_overflow",
                    "La spesa supera il limite rappresentabile.",
                ));
                continue;
            };
            record_currency(&mut shop.currency_references, denomination, exchange);
            shop.spent_copper = spent;
            shop.purchases.push(ShopPurchase {
                entry: item.reference.clone(),
                name: item.name.clone(),
                quantity: purchase.quantity,
                price,
                total_copper: line_total,
            });
        }
        shop.remaining_copper = shop.budget_copper as i64 - shop.spent_copper as i64;
        if shop.remaining_copper < 0 {
            issues.push(shop_issue(
                "/purchases",
                "purchase_budget",
                "I fondi della dotazione iniziale non coprono gli acquisti.",
            ));
        } else {
            pay(&mut shop.coins, shop.spent_copper);
        }
        shop
    }
}
