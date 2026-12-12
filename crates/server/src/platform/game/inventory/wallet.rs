use std::num::NonZeroU8;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Problem, Result, Sheet};

pub(super) const MAX_TOTAL: i64 = 9_007_199_254_740_991;
const VALUE: [i64; 5] = [1, 10, 50, 100, 1_000];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Denomination {
    Cp,
    Sp,
    Ep,
    Gp,
    Pp,
}

const CATALOG_DENOMINATIONS: [(&str, &str); 5] = [
    ("copper-piece", "cp"),
    ("silver-piece", "sp"),
    ("electrum-piece", "ep"),
    ("gold-piece", "gp"),
    ("platinum-piece", "pp"),
];

fn catalog_index(target: &str) -> Option<usize> {
    let name = target
        .strip_prefix("currency.phb-2014.")
        .or_else(|| target.strip_prefix("currency.phb-2024."))?;
    CATALOG_DENOMINATIONS.iter().position(|(id, _)| *id == name)
}

pub(in crate::platform::game) fn catalog_denomination(target: &str) -> Option<&'static str> {
    Some(CATALOG_DENOMINATIONS[catalog_index(target)?].1)
}

pub(in crate::platform::game) fn catalog_currency_matches(target: &str, data: &Value) -> bool {
    let Some(index) = catalog_index(target) else {
        return false;
    };
    if data["symbol"] != CATALOG_DENOMINATIONS[index].1.to_ascii_uppercase() {
        return false;
    }
    if index == Denomination::Gp as usize {
        return data["exchange"].is_null();
    }
    let Some((source, _)) = target.rsplit_once('.') else {
        return false;
    };
    data["exchange"]["currency"]["target"] == format!("{source}.gold-piece")
        && data["exchange"]["amount"].as_f64()
            == Some(VALUE[index] as f64 / VALUE[Denomination::Gp as usize] as f64)
}

pub(in crate::platform::game) fn catalog_price(
    target: &str,
    quantity: i64,
    divisor: NonZeroU8,
) -> Result<Coins> {
    let divisor = i64::from(divisor.get());
    let index = catalog_index(target).ok_or_else(|| {
        Problem::conflict("La moneta del costo non è disponibile nel portafoglio.")
    })?;
    let mut counts = [0; 5];
    counts[index] = quantity;
    let nominal = Coins::from_counts(counts).amount()?;
    if nominal % divisor != 0 {
        return Err(Problem::conflict(
            "Il costo richiede una frazione di moneta indivisibile.",
        ));
    }
    if quantity % divisor == 0 {
        counts[index] /= divisor;
        return Ok(Coins::from_counts(counts));
    }
    Ok(Coins::from_value(nominal / divisor))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::platform) struct Coins {
    pub cp: i64,
    pub sp: i64,
    pub ep: i64,
    pub gp: i64,
    pub pp: i64,
}

impl Coins {
    fn counts(self) -> [i64; 5] {
        [self.cp, self.sp, self.ep, self.gp, self.pp]
    }

    fn from_counts([cp, sp, ep, gp, pp]: [i64; 5]) -> Self {
        Self { cp, sp, ep, gp, pp }
    }

    pub(in crate::platform) fn value(self) -> Result<i64> {
        self.counts()
            .into_iter()
            .zip(VALUE)
            .try_fold(0i64, |sum, (quantity, value)| {
                let next = quantity
                    .checked_mul(value)
                    .filter(|_| quantity >= 0)
                    .and_then(|amount| sum.checked_add(amount))
                    .filter(|total| *total <= MAX_TOTAL);
                next.ok_or_else(invalid_amount)
            })
    }

    pub(super) fn amount(self) -> Result<i64> {
        let value = self.value()?;
        if value == 0 {
            return Err(Problem::bad("Indica una quantità di monete positiva."));
        }
        Ok(value)
    }

    pub(super) fn from_value(mut amount: i64) -> Self {
        let mut counts = [0; 5];
        for index in (0..VALUE.len()).rev() {
            counts[index] = amount / VALUE[index];
            amount %= VALUE[index];
        }
        Self::from_counts(counts)
    }

    pub(super) fn add(self, amount: Self) -> Result<Self> {
        let total = self.value()? + amount.value()?;
        if total > MAX_TOTAL {
            return Err(invalid_amount());
        }
        let mut counts = self.counts();
        for (balance, amount) in counts.iter_mut().zip(amount.counts()) {
            *balance += amount;
        }
        Ok(Self::from_counts(counts))
    }

    pub(super) fn pay(self, amount: Self) -> Result<Self> {
        let mut due = amount.amount()?;
        if self.value()? < due {
            return Err(Problem::conflict("Monete insufficienti."));
        }
        let mut counts = self.counts();
        // Keep denominations unrelated to payment whenever the exact coins are
        // present. The remaining value can be settled from the other coins.
        for ((balance, requested), value) in counts.iter_mut().zip(amount.counts()).zip(VALUE) {
            let paid = (*balance).min(requested);
            *balance -= paid;
            due -= paid * value;
        }
        let (_, remaining) = Self::from_counts(counts).split_value(due)?;
        Ok(remaining)
    }

    /// Draw a value from a shared reward while retaining its denominations
    /// whenever they can already pay that share.
    pub(super) fn split_value(self, mut due: i64) -> Result<(Self, Self)> {
        if due < 0 || due > self.value()? {
            return Err(Problem::internal());
        }
        let mut available = self.counts();
        let mut allocated = [0; 5];
        for index in (0..VALUE.len()).rev() {
            let count = available[index].min(due / VALUE[index]);
            available[index] -= count;
            allocated[index] = count;
            due -= count * VALUE[index];
        }
        let share = Self::from_counts(allocated);
        if due == 0 {
            return Ok((share, Self::from_counts(available)));
        }
        let index = available
            .iter()
            .enumerate()
            .position(|(index, count)| *count > 0 && VALUE[index] > due)
            .ok_or_else(Problem::internal)?;
        available[index] -= 1;
        let remaining = Self::from_counts(available).add(Self::from_value(VALUE[index] - due))?;
        Ok((share.add(Self::from_value(due))?, remaining))
    }

    fn convert(self, from: Self, to: Self) -> Result<Self> {
        if from.amount()? != to.amount()? || from == to {
            return Err(Problem::bad(
                "La conversione deve cambiare le monete e conservare il valore.",
            ));
        }
        let mut counts = self.counts();
        for (balance, amount) in counts.iter_mut().zip(from.counts()) {
            if *balance < amount {
                return Err(Problem::conflict(
                    "Non ci sono abbastanza monete di questa denominazione.",
                ));
            }
            *balance -= amount;
        }
        Self::from_counts(counts).add(to)
    }

    pub(super) fn exchange(
        self,
        from: Denomination,
        to: Denomination,
        quantity: i64,
    ) -> Result<(Self, Self)> {
        if from == to || quantity <= 0 {
            return Err(Problem::bad(
                "Scegli una quantità positiva e due denominazioni diverse.",
            ));
        }
        let mut source = [0; 5];
        source[from as usize] = quantity;
        let source = Self::from_counts(source);
        let total = source.amount()?;
        let target_value = VALUE[to as usize];
        if total % target_value != 0 {
            return Err(Problem::bad(
                "La conversione richiede un numero intero di monete.",
            ));
        }
        let mut target = [0; 5];
        target[to as usize] = total / target_value;
        let target = Self::from_counts(target);
        Ok((self.convert(source, target)?, target))
    }
}

impl Sheet {
    pub(in crate::platform::game) fn wallet(&self) -> Result<Coins> {
        let coins = match self.state.get("coins") {
            Some(data) if !data.is_null() => {
                serde_json::from_value::<Coins>(data.clone()).map_err(|_| Problem::internal())?
            }
            _ => Coins::default(),
        };
        coins.value()?;
        Ok(coins)
    }

    pub(super) fn set_wallet(&mut self, coins: Coins) -> Result<()> {
        self.state["coins"] = serde_json::to_value(coins).map_err(|_| Problem::internal())?;
        Ok(())
    }
}

fn invalid_amount() -> Problem {
    Problem::bad("La quantità di monete è fuori intervallo.")
}

pub(super) fn reason(input: Option<&str>, fallback: &str) -> Result<String> {
    let value = input
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(fallback);
    if value.is_empty() || value.chars().count() > 500 {
        return Err(Problem::bad("Scrivi un motivo da 1 a 500 caratteri."));
    }
    Ok(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_payment_keeps_unrelated_coins_and_cross_denomination_makes_change() {
        let balance = Coins {
            gp: 1,
            pp: 2,
            ..Coins::default()
        };
        let spent = balance
            .pay(Coins {
                cp: 1,
                ..Coins::default()
            })
            .unwrap();
        assert_eq!(spent.value().unwrap(), balance.value().unwrap() - 1);
        assert_eq!(spent.pp, 2);
        let spent = balance
            .pay(Coins {
                pp: 1,
                ..Coins::default()
            })
            .unwrap();
        assert_eq!(spent.gp, 1);
        assert_eq!(spent.pp, 1);
    }

    #[test]
    fn conversion_conserves_value_and_arithmetic_refuses_overflow_or_overspending() {
        let balance = Coins {
            gp: 1,
            ..Coins::default()
        };
        let converted = balance
            .convert(
                balance,
                Coins {
                    sp: 10,
                    ..Coins::default()
                },
            )
            .unwrap();
        assert_eq!(
            converted,
            Coins {
                sp: 10,
                ..Coins::default()
            }
        );
        assert!(
            balance
                .convert(
                    balance,
                    Coins {
                        sp: 11,
                        ..Coins::default()
                    }
                )
                .is_err()
        );
        assert!(
            balance
                .pay(Coins {
                    gp: 2,
                    ..Coins::default()
                })
                .is_err()
        );
        assert!(
            Coins {
                pp: i64::MAX,
                ..Coins::default()
            }
            .value()
            .is_err()
        );
        assert!(
            Coins {
                cp: -1,
                ..Coins::default()
            }
            .value()
            .is_err()
        );
        assert!(
            Coins::from_value(MAX_TOTAL)
                .add(Coins {
                    cp: 1,
                    ..Coins::default()
                })
                .is_err()
        );
    }
}
