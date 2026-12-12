use std::collections::BTreeMap;

use grimoria_compendium::{
    builder::{
        AbilityAssignment, AbilityMethod, Benefit, BuilderInput, BuilderResult, CatalogEntry,
        ChoiceView, EntryRef, SpellPurpose, evaluate,
    },
    domain_schema,
};
use serde_json::{Value, json};

const RANGER: &str = "class.phb-2024.ranger";
const PALADIN: &str = "class.phb-2024.paladin";
const RANGER_STYLE: &str = "feature.phb-2024.classfeature-ranger-xphb-2-fighting-style";
const PALADIN_STYLE: &str = "feature.phb-2024.classfeature-paladin-xphb-2-fighting-style";
const DRUIDIC_WARRIOR: &str = "feat.phb-2024.druidic-warrior";
const BLESSED_WARRIOR: &str = "feat.phb-2024.blessed-warrior";
const ARCHERY: &str = "feat.phb-2024.archery";
const REVIEW: &str = "feat.phb-2024.table-review";
const MAGE: &str = "class.phb-2024.mage";
const FIRST_CANTRIP: &str = "spell.phb-2024.forest-light";
const SECOND_CANTRIP: &str = "spell.phb-2024.forest-whisper";

fn row(id: &str, data: Value) -> CatalogEntry {
    CatalogEntry {
        reference: EntryRef {
            pack_id: "official.phb-2024".into(),
            pack_version: "1.3.0".into(),
            entry_id: id.into(),
            revision: 3,
        },
        kind: id.split('.').next().unwrap().into(),
        name: id.rsplit('.').next().unwrap().into(),
        edition: "2024".into(),
        data,
        relations: Vec::new(),
        dependencies: BTreeMap::new(),
        homebrew: false,
        selectable: true,
        operational: Default::default(),
    }
}

fn class(id: &str, feature: &str, variant: &str) -> CatalogEntry {
    row(
        id,
        json!({
            "hitDie": "d10",
            "multiclassPrerequisites": [],
            "levels":[
                {"level":1},
                {"level":2,
                 "features":[{"target":feature}],
                 "choices":[{"id":"fighting-style-1","min":1,"max":1,"step":"features",
                    "options":[
                        {"id":"variant","entry":{"target":variant},
                         "grants":[{"kind":"entry","entry":{"target":variant}}]},
                        {"id":"archery","entry":{"target":ARCHERY}},
                        {"id":"review","entry":{"target":REVIEW}}
                    ]
                }]},
                {"level":3,"choices":[{"id":"bonus-feat","min":0,"max":1,
                    "options":[{"id":"druidic-warrior","entry":{"target":DRUIDIC_WARRIOR}}]
                }]}
            ]
        }),
    )
}

fn catalog() -> Vec<CatalogEntry> {
    vec![
        class(RANGER, RANGER_STYLE, DRUIDIC_WARRIOR),
        class(PALADIN, PALADIN_STYLE, BLESSED_WARRIOR),
        row(
            MAGE,
            json!({"hitDie": "d6", "multiclassPrerequisites": [], "levels":[{"level":1}]}),
        ),
        row(RANGER_STYLE, json!({})),
        row(PALADIN_STYLE, json!({})),
        row(
            DRUIDIC_WARRIOR,
            json!({
                "category":"FS:R",
                "prerequisites":[{"kind":"rule","description":"Class-linked requirement"}],
                "choices":[{"id":"spell-1-known-1","min":2,"max":2,"step":"spells","spellPurpose":"known",
                    "options":[
                        {"id":"first","entry":{"target":FIRST_CANTRIP}},
                        {"id":"second","entry":{"target":SECOND_CANTRIP}}
                    ]
                }]
            }),
        ),
        row(
            BLESSED_WARRIOR,
            json!({"category":"FS:P","prerequisites":[{"kind":"rule","description":"Class-linked requirement"}]}),
        ),
        row(
            ARCHERY,
            json!({"category":"FS","prerequisites":[{"kind":"any","conditions":[
                {"kind":"entry","entry":{"target":RANGER_STYLE}},
                {"kind":"entry","entry":{"target":PALADIN_STYLE}}
            ]}]}),
        ),
        row(
            REVIEW,
            json!({"category":"FS:R","prerequisites":[{"kind":"rule","description":"The table must grant permission first"}]}),
        ),
        row(FIRST_CANTRIP, json!({"level":0})),
        row(SECOND_CANTRIP, json!({"level":0})),
    ]
}

fn input(rows: &[CatalogEntry], classes: &[&str]) -> BuilderInput {
    BuilderInput {
        classes: classes
            .iter()
            .map(|&id| {
                rows.iter()
                    .find(|row| row.reference.entry_id == id)
                    .unwrap()
                    .reference
                    .clone()
            })
            .collect(),
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::StandardArray,
            scores: [
                ("str", 14),
                ("dex", 15),
                ("con", 12),
                ("int", 10),
                ("wis", 13),
                ("cha", 8),
            ]
            .into_iter()
            .map(|(key, score)| (key.to_owned(), score))
            .collect(),
        }),
        ..BuilderInput::default()
    }
}

fn group<'a>(result: &'a BuilderResult, id: &str) -> &'a ChoiceView {
    result
        .choices
        .iter()
        .find(|group| group.id.rsplit('/').next() == Some(id))
        .unwrap()
}

#[test]
fn legacy_ranger_fighting_style_keeps_druidic_warrior_and_its_cantrip_choices() {
    let rows = catalog();
    let mut input = input(&rows, &[RANGER, RANGER]);
    let preview = evaluate(&rows, &input);
    let style = group(&preview, "fighting-style-1");
    assert!(style.options[0].available, "{:?}", style.options[0].issues);
    assert!(style.options[1].available);
    assert_eq!(style.options[2].issues[0].code, "manual_prerequisite");

    input
        .choices
        .insert(style.id.clone(), vec!["variant".into()]);
    let selected = evaluate(&rows, &input);
    let cantrips = group(&selected, "spell-1-known-1");
    assert_eq!(selected.retained_choices[&style.id], ["variant"]);
    assert_eq!((cantrips.min, cantrips.max), (2, 2));
    assert_eq!(cantrips.spell_purpose, Some(SpellPurpose::Known));
    assert_eq!(
        cantrips.parent_choice_id.as_deref(),
        Some(style.id.as_str())
    );
    assert!(
        cantrips
            .options
            .iter()
            .all(|option| option.spell_level == Some(0) && option.available)
    );

    input
        .choices
        .insert(cantrips.id.clone(), vec!["first".into(), "second".into()]);
    let selected = evaluate(&rows, &input);
    assert_eq!(selected.retained_choices[&cantrips.id], ["first", "second"]);
    for id in [FIRST_CANTRIP, SECOND_CANTRIP] {
        assert!(selected.grants.iter().any(|grant| {
            grant.source.entry_id == DRUIDIC_WARRIOR
                && matches!(&grant.benefit,
                Benefit::Entry {entry, ..} if entry.entry_id == id)
        }));
    }

    input
        .choices
        .insert(style.id.clone(), vec!["archery".into()]);
    let revised = evaluate(&rows, &input);
    assert_eq!(revised.retained_choices[&style.id], ["archery"]);
    assert!(!revised.retained_choices.contains_key(&cantrips.id));
    assert!(
        !revised
            .choices
            .iter()
            .any(|choice| choice.id == cantrips.id)
    );
    assert!(
        !revised
            .grants
            .iter()
            .any(|grant| grant.source.entry_id == DRUIDIC_WARRIOR)
    );
}

#[test]
fn multiclass_levels_unlock_the_style_only_when_the_ranger_reaches_level_two() {
    let rows = catalog();
    let before = evaluate(&rows, &input(&rows, &[MAGE, RANGER]));
    assert!(
        !before
            .choices
            .iter()
            .any(|group| group.id.ends_with("/fighting-style-1"))
    );

    let after = evaluate(&rows, &input(&rows, &[MAGE, RANGER, RANGER]));
    let style = group(&after, "fighting-style-1");
    assert_eq!(style.level, 3);
    assert!(style.options[0].available, "{:?}", style.options[0].issues);
}

#[test]
fn a_class_specific_style_requires_its_own_class_feature_choice() {
    let mut rows = catalog();
    let paladin = rows
        .iter_mut()
        .find(|row| row.reference.entry_id == PALADIN)
        .unwrap();
    paladin.data["levels"][1]["choices"][0]["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"wrong-class","entry":{"target":DRUIDIC_WARRIOR}}));
    let paladin = evaluate(&rows, &input(&rows, &[PALADIN, PALADIN]));
    let style = group(&paladin, "fighting-style-1");
    assert!(style.options[0].available, "{:?}", style.options[0].issues);
    let rejected = style
        .options
        .iter()
        .find(|option| option.id == "wrong-class")
        .unwrap();
    assert_eq!(rejected.issues[0].code, "prerequisite");

    let ranger = evaluate(&rows, &input(&rows, &[RANGER, RANGER, RANGER]));
    assert_eq!(
        group(&ranger, "bonus-feat").options[0].issues[0].code,
        "prerequisite"
    );
}

#[test]
fn a_hidden_class_feature_cannot_satisfy_the_style_prerequisite() {
    let mut rows = catalog();
    rows.iter_mut()
        .find(|row| row.reference.entry_id == RANGER_STYLE)
        .unwrap()
        .selectable = false;
    let preview = evaluate(&rows, &input(&rows, &[RANGER, RANGER]));
    assert_eq!(
        group(&preview, "fighting-style-1").options[0].issues[0].code,
        "reference_unavailable"
    );
}

#[test]
fn a_visible_but_unacquired_feature_cannot_satisfy_the_style_prerequisite() {
    let mut rows = catalog();
    let ranger = rows
        .iter_mut()
        .find(|row| row.reference.entry_id == RANGER)
        .unwrap();
    ranger.data["levels"][1]["features"] = json!([]);
    let preview = evaluate(&rows, &input(&rows, &[RANGER, RANGER]));
    assert_eq!(
        group(&preview, "fighting-style-1").options[0].issues[0].code,
        "prerequisite"
    );
}

#[test]
fn a_descriptive_homebrew_prerequisite_is_not_treated_as_an_official_legacy_rule() {
    let mut rows = catalog();
    let feat = rows
        .iter_mut()
        .find(|row| row.reference.entry_id == DRUIDIC_WARRIOR)
        .unwrap();
    feat.homebrew = true;
    let preview = evaluate(&rows, &input(&rows, &[RANGER, RANGER]));
    assert_eq!(
        group(&preview, "fighting-style-1").options[0].issues[0].code,
        "manual_prerequisite"
    );
}

#[test]
fn typed_class_feature_choice_prerequisites_work_in_new_packs() {
    let mut rows = catalog();
    let feat = rows
        .iter_mut()
        .find(|row| row.reference.entry_id == DRUIDIC_WARRIOR)
        .unwrap();
    feat.data["prerequisites"] = json!([{"kind":"classFeatureChoice", "class":{"target":RANGER},
        "level":2, "feature":{"target":RANGER_STYLE}, "choice":"fighting-style-1"}]);
    assert!(domain_schema::validate_data("feat", &feat.data, "").is_empty());
    for row in &mut rows {
        row.reference.pack_version = "1.4.0".into();
    }
    let ranger = evaluate(&rows, &input(&rows, &[RANGER, RANGER, RANGER]));
    assert!(group(&ranger, "fighting-style-1").options[0].available);
    assert_eq!(
        group(&ranger, "bonus-feat").options[0].issues[0].code,
        "prerequisite"
    );
}

#[test]
fn a_pack_can_exclude_a_previously_acquired_option_from_later_class_choices() {
    let source = "class.demo.traveller";
    let choice = json!({"id":"discipline","min":1,"max":1,"step":"options","options":[
        {"id":"wind","entry":{"target":"option.demo.wind"},"excludeOwned":true},
        {"id":"stone","entry":{"target":"option.demo.stone"},"excludeOwned":true}
    ]});
    let class = json!({"hitDie":"d8","levels":[{"level":1,"choices":[choice]},
        {"level":2,"choices":[choice]}]});
    let issues = domain_schema::validate_data("class", &class, "/data");
    assert!(issues.is_empty(), "{issues:?}");
    let rows = vec![
        row(source, class),
        row("option.demo.wind", json!({})),
        row("option.demo.stone", json!({})),
    ];
    let mut build = input(&rows, &[source, source]);
    let first = group(&evaluate(&rows, &build), "discipline").id.clone();
    build.choices.insert(first.clone(), vec!["wind".into()]);
    let result = evaluate(&rows, &build);
    let next = result
        .choices
        .iter()
        .find(|c| c.id != first && c.id.ends_with("/discipline"))
        .unwrap();
    let wind = next.options.iter().find(|op| op.id == "wind").unwrap();
    assert!(!wind.available);
    assert!(
        wind.issues
            .iter()
            .any(|issue| issue.code == "already_acquired")
    );
    assert!(
        next.options
            .iter()
            .find(|op| op.id == "stone")
            .unwrap()
            .available
    );
    build.choices.insert(next.id.clone(), vec!["wind".into()]);
    let replay = evaluate(&rows, &build);
    assert!(!replay.retained_choices.contains_key(&next.id));
    assert_eq!(replay.retained_choices[&first], ["wind"]);
}
