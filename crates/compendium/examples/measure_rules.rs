//! Reproducible CPU measurements of the public, synthetic rules fixture.
use grimoria_compendium::{
    builder::Ability,
    rules::{Context, Definition, Truth},
    semantic::{SHIELD, equipment_has_tag},
};
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};

struct Sheet {
    equipped: Vec<Value>,
}

impl Context for Sheet {
    fn equipped_tag(&self, tag: &str) -> Truth {
        self.equipped
            .iter()
            .any(|item| equipment_has_tag(item, tag))
            .into()
    }
    fn incapacitated(&self) -> Truth {
        Truth::False
    }
    fn ability_modifier(&self, _: Ability) -> Option<i32> {
        Some(3)
    }
}

fn measure<T>(operation: impl Fn() -> T) -> Value {
    const BATCH: u128 = 5000;
    for _ in 0..BATCH {
        black_box(operation());
    }
    let mut samples = Vec::new();
    for _ in 0..31 {
        let start = Instant::now();
        for _ in 0..BATCH {
            black_box(operation());
        }
        samples.push(start.elapsed().as_nanos() / BATCH);
    }
    samples.sort_unstable();
    json!({"samples":samples.len(),"callsPerSample":BATCH,"unit":"ns/call","p50":samples[15],"p95":samples[29]})
}

fn main() {
    let doc: Value = serde_json::from_str(include_str!(
        "../../../contracts/rules/fixtures/resonance.json"
    ))
    .unwrap();
    let def: Definition =
        serde_json::from_value(doc["entries"][0]["data"]["rules"].clone()).unwrap();
    def.validate().unwrap();
    let predicate = def.requires.unwrap();
    let value = def.contributions[0].value.as_ref().unwrap();
    let mut sheet = Sheet {
        equipped: vec![json!({"kind":"weapon","data":{}}); 31],
    };
    sheet
        .equipped
        .push(json!({"kind":"shield","data":{"armorBonus":3}}));
    let shield = sheet.equipped.last().unwrap();
    assert_eq!(predicate.evaluate(&sheet), Truth::False);
    assert_eq!(value.evaluate(&sheet), Ok(3));
    println!(
        "{}",
        json!({
            "singleItemTag":measure(||equipment_has_tag(black_box(shield),black_box(SHIELD))),
            "predicate32Items":measure(||black_box(&predicate).evaluate(black_box(&sheet))),
            "expression":measure(||black_box(value).evaluate(black_box(&sheet)))
        })
    );
}
