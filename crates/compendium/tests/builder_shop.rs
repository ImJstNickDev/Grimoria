use std::collections::BTreeMap;

use grimoria_compendium::builder::{
    BuilderInput, CatalogEntry, EntryRef, evaluate, evaluate_advancement,
};
use serde_json::{Value, json};

fn reference(id: &str) -> EntryRef {
    EntryRef {
        pack_id: "demo.gear".into(),
        pack_version: "1.0.0".into(),
        entry_id: id.into(),
        revision: 1,
    }
}

fn entry(id: &str, data: Value, selectable: bool) -> CatalogEntry {
    CatalogEntry {
        reference: reference(id),
        kind: id.split('.').next().unwrap().into(),
        edition: "system".into(),
        name: id.rsplit('.').next().unwrap().into(),
        data,
        relations: Vec::new(),
        dependencies: BTreeMap::new(),
        homebrew: false,
        selectable,
        operational: Default::default(),
    }
}

fn catalog() -> Vec<CatalogEntry> {
    vec![
        entry("species.gear.human", json!({}), true),
        entry(
            "class.gear.explorer",
            json!({"hitDie":"d8", "levels":[
                {"level":1, "choices":[{"id":"kit", "min":1, "max":1, "options":[
                    {"id":"kit", "grants":[
                        {"kind":"entry", "entry":{"target":"armor.gear.leather"}},
                        {"kind":"entry", "entry":{"target":"currency.gear.gold"}, "quantity":2}
                    ]},
                    {"id":"coins", "grants":[
                        {"kind":"entry", "entry":{"target":"currency.gear.gold"}, "quantity":6}
                    ]}
                ]}]},
                {"level":2, "grants":[{"kind":"entry", "entry":{"target":"currency.gear.gold"}, "quantity":50}]}
            ]}),
            true,
        ),
        entry(
            "background.gear.trader",
            json!({"choices":[{"id":"kit", "min":1, "max":1, "options":[
                {"id":"kit", "grants":[
                    {"kind":"entry", "entry":{"target":"item.gear.rope"}, "quantity":2},
                    {"kind":"entry", "entry":{"target":"currency.gear.silver"}, "quantity":3}
                ]},
                {"id":"coins", "grants":[
                    {"kind":"entry", "entry":{"target":"currency.gear.gold"}, "quantity":3}
                ]}
            ]}]}),
            true,
        ),
        entry("currency.gear.gold", json!({"symbol":"GP"}), true),
        entry("currency.gear.silver", json!({"symbol":"sp"}), true),
        entry("currency.gear.tokens", json!({"symbol":"tok"}), true),
        entry("currency.gear.hidden", json!({"symbol":"gp"}), false),
        entry(
            "item.gear.rope",
            json!({"cost":{"amount":0.29,"currency":{"target":"currency.gear.gold"}}}),
            true,
        ),
        entry(
            "armor.gear.leather",
            json!({"armorClass":11,"cost":{"amount":1,"currency":{"target":"currency.gear.gold"}}}),
            true,
        ),
        entry(
            "item.gear.fraction",
            json!({"cost":{"amount":0.001,"currency":{"target":"currency.gear.gold"}}}),
            true,
        ),
        entry(
            "currency.gear.copper",
            json!({"symbol":"CP","exchange":{"amount":0.01,"currency":{"target":"currency.gear.gold"}}}),
            true,
        ),
        entry(
            "currency.gear.false-gold",
            json!({"symbol":"GP","exchange":{"amount":100,"currency":{"target":"currency.gear.silver"}}}),
            true,
        ),
        entry(
            "item.gear.false-wallet",
            json!({"cost":{"amount":1,"currency":{"target":"currency.gear.false-gold"}}}),
            true,
        ),
        entry(
            "item.gear.bullet",
            json!({"cost":{"amount":0.2,"currency":{"target":"currency.gear.copper"}}}),
            true,
        ),
        entry("item.gear.no-price", json!({}), true),
        entry(
            "item.gear.secret",
            json!({"cost":{"amount":1,"currency":{"target":"currency.gear.gold"}}}),
            false,
        ),
        entry(
            "item.gear.wrong-currency",
            json!({"cost":{"amount":1,"currency":{"target":"currency.gear.tokens"}}}),
            true,
        ),
        entry(
            "item.gear.hidden-currency",
            json!({"cost":{"amount":1,"currency":{"target":"currency.gear.hidden"}}}),
            true,
        ),
    ]
}

fn build(
    catalog: &[CatalogEntry],
    class_kit: &str,
    background_kit: &str,
    purchases: Value,
) -> BuilderInput {
    let mut build = json!({
        "species":reference("species.gear.human"), "background":reference("background.gear.trader"),
        "classes":[reference("class.gear.explorer")],
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}}
    });
    let available = evaluate(catalog, &serde_json::from_value(build.clone()).unwrap());
    build["choices"] = json!(
        available
            .choices
            .iter()
            .map(|choice| {
                let branch = if choice.source.entry_id.starts_with("class.") {
                    class_kit
                } else {
                    background_kit
                };
                (choice.id.as_str(), [branch])
            })
            .collect::<BTreeMap<_, _>>()
    );
    build["purchases"] = purchases;
    serde_json::from_value(build).unwrap()
}

fn purchase(id: &str, quantity: u64) -> Value {
    json!({"entry":reference(id),"quantity":quantity})
}

#[test]
fn purchase_uses_both_sources_and_exact_copper_change() {
    let catalog = catalog();
    let input = build(
        &catalog,
        "kit",
        "kit",
        json!([purchase("item.gear.rope", 3)]),
    );
    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    assert!(result.references.contains(&reference("item.gear.rope")));
    let shop = serde_json::to_value(result).unwrap();
    assert_eq!(shop["shop"]["budgetCopper"], 230);
    assert_eq!(shop["shop"]["spentCopper"], 87);
    assert_eq!(shop["shop"]["remainingCopper"], 143);
    assert_eq!(shop["shop"]["purchases"][0]["totalCopper"], 87);
    let sources = shop["shop"]["sources"].as_array().unwrap();
    let background = sources
        .iter()
        .find(|source| source["source"]["entryId"] == "background.gear.trader")
        .unwrap();
    assert_eq!(background["items"][0]["quantity"], 2);
    assert_eq!(background["coins"]["sp"], 3);
    let first_class = sources
        .iter()
        .find(|source| source["source"]["entryId"] == "class.gear.explorer")
        .unwrap();
    assert_eq!(first_class["items"][0]["quantity"], 1);
    assert_eq!(first_class["coins"]["gp"], 2);
}

#[test]
fn reverting_kit_or_using_later_grants_cannot_cover_an_overspend() {
    let catalog = catalog();
    let cart = json!([purchase("armor.gear.leather", 4)]);
    let rich = build(&catalog, "coins", "kit", cart.clone());
    assert!(evaluate(&catalog, &rich).complete);
    let mut poor = build(&catalog, "kit", "kit", cart);
    poor.classes.push(reference("class.gear.explorer"));
    let result = evaluate(&catalog, &poor);
    assert!(!result.complete);
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.path == "/purchases" && issue.code == "purchase_budget")
    );
    let shop = serde_json::to_value(result).unwrap();
    assert_eq!(shop["shop"]["budgetCopper"], 230);
    assert_eq!(shop["shop"]["remainingCopper"], -170);
}

#[test]
fn inaccessible_wrong_kind_and_unpayable_items_never_enter_a_cart() {
    let catalog = catalog();
    for id in [
        "item.gear.missing",
        "item.gear.secret",
        "item.gear.no-price",
        "item.gear.fraction",
        "item.gear.wrong-currency",
        "item.gear.hidden-currency",
        "item.gear.false-wallet",
        "currency.gear.tokens",
    ] {
        let input = build(&catalog, "coins", "coins", json!([purchase(id, 1)]));
        let result = evaluate(&catalog, &input);
        assert!(!result.complete, "{id}");
        assert!(
            result
                .issues
                .iter()
                .any(|issue| issue.path == "/purchases/0"),
            "{id}"
        );
        assert!(!result.references.contains(&reference(id)), "{id}");
    }
}

#[test]
fn duplicate_and_out_of_range_quantities_are_rejected() {
    let catalog = catalog();
    for cart in [
        json!([purchase("item.gear.rope", 0)]),
        json!([purchase("item.gear.rope", 1001)]),
        json!([purchase("item.gear.rope", 2), purchase("item.gear.rope", 2)]),
    ] {
        let input = build(&catalog, "coins", "coins", cart);
        assert!(
            evaluate(&catalog, &input)
                .issues
                .iter()
                .any(|issue| issue.path.starts_with("/purchases/"))
        );
    }
}

#[test]
fn purchased_armor_is_owned_and_history_needs_no_current_purchase_price() {
    let mut catalog = catalog();
    let mut input = build(
        &catalog,
        "coins",
        "kit",
        json!([purchase("armor.gear.leather", 1)]),
    );
    input.equipped.push(reference("armor.gear.leather"));
    let activated = evaluate(&catalog, &input);
    assert!(activated.complete, "{:?}", activated.issues);
    let armor = catalog
        .iter_mut()
        .find(|entry| entry.kind == "armor")
        .unwrap();
    armor.data.as_object_mut().unwrap().remove("cost");
    armor.selectable = false;
    input.historical_references.extend(activated.references);
    let replayed = evaluate_advancement(&catalog, &input, 0);
    assert!(replayed.complete, "{:?}", replayed.issues);
    assert_eq!(activated.stats.values["armor.class"].value, 13.0);
    assert_eq!(replayed.stats.values["armor.class"].value, 13.0);
    assert!(
        replayed
            .references
            .contains(&reference("armor.gear.leather"))
    );
}

#[test]
fn fractional_copper_prices_are_payable_in_whole_coin_lots() {
    let catalog = catalog();
    let input = build(
        &catalog,
        "kit",
        "kit",
        json!([purchase("item.gear.bullet", 5)]),
    );
    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    let shop = serde_json::to_value(result).unwrap();
    assert_eq!(shop["shop"]["purchases"][0]["price"]["quantityStep"], 5);
    assert_eq!(shop["shop"]["purchases"][0]["price"]["lotCopper"], 1);
    assert_eq!(
        shop["shop"]["purchases"][0]["price"]["originalAmount"],
        "0.2"
    );
    assert_eq!(shop["shop"]["spentCopper"], 1);
    let odd = build(
        &catalog,
        "kit",
        "kit",
        json!([purchase("item.gear.bullet", 4)]),
    );
    assert!(
        evaluate(&catalog, &odd)
            .issues
            .iter()
            .any(|issue| issue.code == "purchase_fraction")
    );
}
