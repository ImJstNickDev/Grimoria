use std::collections::BTreeMap;

use grimoria_compendium::{
    Relation,
    builder::{
        AbilityAssignment, AbilityMethod, Benefit, BuilderInput, CatalogEntry, ChoiceStep,
        EntryRef, ReplacementInput, evaluate,
    },
};
use serde_json::{Value, json};

fn entry(id: &str, pack: &str, data: Value) -> CatalogEntry {
    CatalogEntry {
        reference: EntryRef {
            pack_id: pack.into(),
            pack_version: "1.0.0".into(),
            entry_id: id.into(),
            revision: 1,
        },
        kind: id.split('.').next().unwrap().into(),
        name: id.rsplit('.').next().unwrap().into(),
        edition: "system".into(),
        data,
        relations: Vec::new(),
        dependencies: BTreeMap::new(),
        selectable: true,
    }
}

fn spell(id: &str, rank: u8, class: &CatalogEntry) -> CatalogEntry {
    let mut spell = entry(id, "demo.expansion", json!({"level": rank}));
    spell.dependencies.insert(
        class.reference.pack_id.clone(),
        class.reference.pack_version.clone(),
    );
    spell.relations.push(Relation {
        kind: "addToSpellList".into(),
        target: class.reference.entry_id.clone(),
    });
    spell
}

fn track(id: &str, maximums: &[u8]) -> CatalogEntry {
    entry(
        id,
        "demo.core",
        json!({"levels": maximums.iter().enumerate().map(|(index, maximum)|
        json!({"level": index + 1, "maximum": maximum})).collect::<Vec<_>>() }),
    )
}

#[test]
fn spellbook_choices_obey_class_slots_and_preparation_uses_the_book() {
    let class = entry(
        "class.demo.scholar",
        "demo.core",
        json!({
            "hitDie": "d8",
            "levels": [{"level": 1}, {"level": 2}],
            "spellcasting": {
                "cantrips": {"target": "progression.demo.cantrips"},
                "spellbook": {"target": "progression.demo.book"},
                "prepared": {"target": "progression.demo.prepared"},
                "slots": [
                    {"level": 1, "progression": {"target": "progression.demo.slots"}},
                    {"level": 2, "progression": {"target": "progression.demo.higher"}}
                ]
            }
        }),
    );
    let light = spell("spell.demo.light", 0, &class);
    let motion = spell("spell.demo.motion", 1, &class);
    let sound = spell("spell.demo.sound", 1, &class);
    let gravity = spell("spell.demo.gravity", 2, &class);
    let mut hidden = spell("spell.demo.hidden", 1, &class);
    hidden.selectable = false;
    let unrelated = entry("spell.demo.unrelated", "demo.core", json!({"level": 1}));
    let catalog = [
        class.clone(),
        light,
        motion.clone(),
        sound,
        gravity.clone(),
        hidden,
        unrelated,
        track("progression.demo.cantrips", &[1, 1]),
        track("progression.demo.book", &[1, 2]),
        track("progression.demo.prepared", &[1, 2]),
        track("progression.demo.slots", &[2, 3]),
        track("progression.demo.higher", &[0, 1]),
    ];
    let mut build = BuilderInput {
        classes: vec![class.reference.clone(), class.reference.clone()],
        ..BuilderInput::default()
    };
    let before = evaluate(&catalog, &build);
    let book_one = before
        .choices
        .iter()
        .find(|row| row.level == 1 && row.label == "Libro degli incantesimi")
        .unwrap();
    assert_eq!(book_one.min, 1);
    assert_eq!(book_one.step, ChoiceStep::Spells);
    assert_eq!(
        book_one.selection_track.as_deref(),
        Some("class.demo.scholar@demo.core@1.0.0@1/spellbook")
    );
    assert_eq!(
        book_one.options.iter().filter(|row| row.available).count(),
        2
    );
    assert!(
        book_one
            .options
            .iter()
            .all(|row| row.entry.as_ref() != Some(&gravity.reference))
    );
    let book_two = before
        .choices
        .iter()
        .find(|row| row.level == 2 && row.label == "Libro degli incantesimi")
        .unwrap();
    assert_eq!(book_two.min, 1);
    assert!(
        book_two
            .options
            .iter()
            .any(|row| row.entry.as_ref() == Some(&gravity.reference) && row.available)
    );
    assert_eq!(
        before
            .choices
            .iter()
            .filter(|row| row.label == "Trucchetti")
            .count(),
        1
    );
    let prepared_one = before
        .choices
        .iter()
        .find(|row| row.level == 1 && row.label == "Incantesimi preparati")
        .unwrap();
    assert!(prepared_one.options.iter().all(|row| !row.available));
    build
        .choices
        .insert(book_one.id.clone(), vec![motion.reference.key()]);
    let after = evaluate(&catalog, &build);
    let prepared_one = after
        .choices
        .iter()
        .find(|row| row.id == prepared_one.id)
        .unwrap();
    assert_eq!(
        prepared_one
            .options
            .iter()
            .filter(|row| row.available)
            .count(),
        1
    );
    assert!(
        prepared_one
            .options
            .iter()
            .any(|row| row.entry.as_ref() == Some(&motion.reference) && row.available)
    );
    let book_two = after
        .choices
        .iter()
        .find(|row| row.id == book_two.id)
        .unwrap();
    assert!(
        book_two
            .options
            .iter()
            .all(|row| row.entry.as_ref() != Some(&motion.reference) || !row.available)
    );
}

#[test]
fn declared_level_feat_choice_combines_categories_and_exact_candidates() {
    let class = entry(
        "class.demo.scout",
        "demo.core",
        json!({
            "hitDie": "d8",
            "levels": [{"level": 1}, {"level": 2, "featChoices": [{
                "id":"training","categories":["general"],"entries":[{"target":"feat.demo.craft"}]
            }]}]
        }),
    );
    let special = entry(
        "feat.demo.craft",
        "demo.core",
        json!({"category": "special", "repeatable": true}),
    );
    let general = entry(
        "feat.demo.watch",
        "demo.expansion",
        json!({"category": "general"}),
    );
    let gated = entry(
        "feat.demo.read",
        "demo.expansion",
        json!({"category": "general", "prerequisites": [{"kind":"ability","ability":"int","minimum":18}]}),
    );
    let excluded = entry(
        "feat.demo.forbid",
        "demo.expansion",
        json!({"category": "special"}),
    );
    let catalog = [
        class.clone(),
        special.clone(),
        general.clone(),
        gated.clone(),
        excluded,
    ];
    let build = BuilderInput {
        classes: vec![class.reference.clone(), class.reference],
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::StandardArray,
            scores: ["str", "dex", "con", "int", "wis", "cha"]
                .into_iter()
                .zip([15, 14, 13, 12, 10, 8])
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        }),
        ..BuilderInput::default()
    };
    let result = evaluate(&catalog, &build);
    let decision = result
        .choices
        .iter()
        .find(|row| row.level == 2 && row.label == "Talento")
        .unwrap();
    assert_eq!(decision.min, 1);
    assert_eq!(decision.options.len(), 3);
    for reference in [&special.reference, &general.reference] {
        assert!(
            decision
                .options
                .iter()
                .any(|item| item.entry.as_ref() == Some(reference) && item.available)
        );
    }
    assert!(
        decision
            .options
            .iter()
            .any(|item| item.entry.as_ref() == Some(&gated.reference) && !item.available)
    );
}

#[test]
fn a_declared_explicit_list_selects_only_its_spells() {
    let mut class = entry(
        "class.demo.scholar",
        "demo.core",
        json!({
            "hitDie": "d8",
            "levels": [{"level": 1}],
            "spellcasting": {
                "cantrips": {"target": "progression.demo.cantrips"},
                "list": {"entries": [{"target": "spell.demo.neon"}]}
            }
        }),
    );
    class
        .dependencies
        .insert("demo.expansion".into(), "1.0.0".into());
    let neon = entry("spell.demo.neon", "demo.expansion", json!({"level": 0}));
    let light = spell("spell.demo.light", 0, &class);
    let catalog = [
        class.clone(),
        neon.clone(),
        light,
        track("progression.demo.cantrips", &[1]),
    ];
    let result = evaluate(
        &catalog,
        &BuilderInput {
            classes: vec![class.reference],
            ..BuilderInput::default()
        },
    );
    let choice = result
        .choices
        .iter()
        .find(|row| row.label == "Trucchetti")
        .unwrap();
    assert_eq!(choice.options.len(), 1);
    assert_eq!(choice.options[0].entry.as_ref(), Some(&neon.reference));
}

#[test]
fn a_prepared_swap_uses_the_same_class_list_and_excludes_cantrips_and_owned_spells() {
    let class = entry(
        "class.demo.scholar",
        "demo.core",
        json!({
            "hitDie": "d8",
            "levels": [{"level": 1}, {"level": 2}],
            "spellcasting": {
                "cantrips": {"target": "progression.demo.cantrips"},
                "prepared": {"target": "progression.demo.prepared"},
                "preparedReplacement": true,
                "slots": [{"level": 1, "progression": {"target": "progression.demo.slots"}}]
            }
        }),
    );
    let light = spell("spell.demo.light", 0, &class);
    let motion = spell("spell.demo.motion", 1, &class);
    let sound = spell("spell.demo.sound", 1, &class);
    let gravity = spell("spell.demo.gravity", 2, &class);
    let catalog = [
        class.clone(),
        light.clone(),
        motion.clone(),
        sound.clone(),
        gravity,
        track("progression.demo.cantrips", &[1, 1]),
        track("progression.demo.prepared", &[1, 1]),
        track("progression.demo.slots", &[2, 3]),
    ];
    let mut build = BuilderInput {
        classes: vec![class.reference.clone(), class.reference],
        ..BuilderInput::default()
    };
    for group in evaluate(&catalog, &build).choices {
        let choice = if group.label == "Trucchetti" {
            &light
        } else {
            &motion
        };
        build.choices.insert(group.id, vec![choice.reference.key()]);
    }
    let result = evaluate(&catalog, &build);
    assert_eq!(result.replacements.len(), 1);
    let replacement = &result.replacements[0];
    assert_eq!(replacement.level, 2);
    assert_eq!(replacement.candidates.len(), 1);
    assert_eq!(
        replacement.candidates[0].options[0].entry.as_ref(),
        Some(&motion.reference)
    );
    assert_eq!(replacement.options.len(), 2);
    assert!(
        replacement
            .options
            .iter()
            .any(|option| option.entry.as_ref() == Some(&motion.reference) && !option.available)
    );
    assert!(
        replacement
            .options
            .iter()
            .any(|option| option.entry.as_ref() == Some(&sound.reference) && option.available)
    );
    build.replacements.insert(
        replacement.id.clone(),
        ReplacementInput {
            choice_id: replacement.candidates[0].id.clone(),
            old_option: motion.reference.key(),
            new_option: sound.reference.key(),
        },
    );
    let updated = evaluate(&catalog, &build);
    assert_eq!(updated.applied_replacements.len(), 1);
    assert_eq!(updated.applied_replacements[0].removed, motion.reference);
    assert_eq!(updated.applied_replacements[0].acquired, sound.reference);
    let grants: Vec<_> = updated
        .grants
        .iter()
        .filter_map(|grant| match &grant.benefit {
            Benefit::Entry { entry, .. } => Some(entry),
            _ => None,
        })
        .collect();
    assert!(grants.contains(&&light.reference));
    assert!(grants.contains(&&sound.reference));
    assert!(!grants.contains(&&motion.reference));
    assert!(updated.references.contains(&motion.reference));

    let mut delayed = catalog.clone();
    let progression = delayed
        .iter_mut()
        .find(|row| row.reference.entry_id == "progression.demo.prepared")
        .unwrap();
    progression.data["levels"][0]["maximum"] = json!(0);
    let first_preparation = evaluate(
        &delayed,
        &BuilderInput {
            classes: build.classes,
            ..BuilderInput::default()
        },
    );
    assert!(
        first_preparation
            .choices
            .iter()
            .any(|group| group.level == 2 && group.label == "Incantesimi preparati")
    );
    assert!(first_preparation.replacements.is_empty());
}

#[test]
fn subclass_preparation_is_free_and_scoped_to_the_owning_class() {
    let mut wizard = entry("class.demo.wizard", "demo.core", casting_fixture());
    wizard.data["spellcasting"]["spellbook"] = json!({"target": "progression.demo.spellbook"});
    let mut cleric = entry("class.demo.cleric", "demo.core", casting_fixture());
    cleric.data["subclassLevel"] = json!(1);
    cleric.data["spellcasting"]["preparedReplacement"] = json!(true);
    let automatic = spell("spell.demo.light", 1, &wizard);
    let choice = spell("spell.demo.choice", 1, &cleric);
    let mut automatic = automatic;
    automatic.relations.push(Relation {
        kind: "addToSpellList".into(),
        target: cleric.reference.entry_id.clone(),
    });
    let mut domain = entry(
        "subclass.demo.domain",
        "demo.core",
        json!({
            "parent": {"target": "class.demo.cleric"},
            "levels": [{"level": 1, "grants": [{
                "kind": "entry", "entry": {"target": "spell.demo.light"},
                "preparedFor": {"target": "class.demo.cleric"}
            }, {
                "kind": "entry", "entry": {"target": "spell.demo.light"},
                "preparedFor": {"target": "class.demo.cleric"}
            }, {
                "kind": "entry", "entry": {"target": "spell.demo.choice"}
            }]}]
        }),
    );
    domain
        .dependencies
        .insert("demo.expansion".into(), "1.0.0".into());
    let catalog = [
        wizard.clone(),
        cleric.clone(),
        domain.clone(),
        automatic.clone(),
        choice.clone(),
        track("progression.demo.spellbook", &[1]),
        track("progression.demo.prepared", &[1]),
        track("progression.demo.slots", &[1]),
    ];
    let mut input = BuilderInput {
        classes: vec![
            cleric.reference.clone(),
            wizard.reference.clone(),
            cleric.reference.clone(),
        ],
        ..BuilderInput::default()
    };
    let initial = evaluate(&catalog, &input);
    let domain_choice = initial
        .choices
        .iter()
        .find(|row| {
            row.options
                .iter()
                .any(|option| option.entry.as_ref() == Some(&domain.reference))
        })
        .unwrap();
    let prepare = |source: &EntryRef| {
        initial
            .choices
            .iter()
            .find(|row| row.source == *source && row.label == "Incantesimi preparati")
            .unwrap()
    };
    let book = initial
        .choices
        .iter()
        .find(|row| row.label == "Libro degli incantesimi")
        .unwrap();
    let domain_option = domain_choice
        .options
        .iter()
        .find(|option| option.entry.as_ref() == Some(&domain.reference))
        .unwrap();
    input
        .choices
        .insert(domain_choice.id.clone(), vec![domain_option.id.clone()]);
    input
        .choices
        .insert(book.id.clone(), vec![automatic.reference.key()]);
    input.choices.insert(
        prepare(&cleric.reference).id.clone(),
        vec![automatic.reference.key()],
    );
    input.choices.insert(
        prepare(&wizard.reference).id.clone(),
        vec![automatic.reference.key()],
    );

    let result = evaluate(&catalog, &input);
    assert_eq!(result.always_prepared_spells.len(), 1);
    assert_eq!(result.always_prepared_spells[0].class, cleric.reference);
    assert_eq!(result.always_prepared_spells[0].entry, automatic.reference);
    assert_eq!(result.always_prepared_spells[0].source, domain.reference);
    assert!(result.retained_choices.contains_key(&book.id));
    assert!(
        !result
            .retained_choices
            .contains_key(&prepare(&cleric.reference).id)
    );
    assert!(
        result
            .retained_choices
            .contains_key(&prepare(&wizard.reference).id)
    );
    let cleric_preparation = result
        .choices
        .iter()
        .find(|row| row.id == prepare(&cleric.reference).id)
        .unwrap();
    assert_eq!(cleric_preparation.min, 1);
    let available: Vec<_> = cleric_preparation
        .options
        .iter()
        .filter(|option| option.available)
        .collect();
    assert_eq!(available.len(), 1);
    assert_eq!(available[0].entry.as_ref(), Some(&choice.reference));

    input.choices.insert(
        prepare(&cleric.reference).id.clone(),
        vec![choice.reference.key()],
    );
    let selected = evaluate(&catalog, &input);
    let rule = selected
        .replacements
        .iter()
        .find(|rule| rule.source == cleric.reference)
        .unwrap();
    assert_eq!(
        rule.candidates[0].options[0].entry.as_ref(),
        Some(&choice.reference)
    );
    assert!(
        rule.options
            .iter()
            .any(|option| option.entry.as_ref() == Some(&automatic.reference) && !option.available)
    );
}

fn casting_fixture() -> Value {
    json!({"levels": [{"level": 1}, {"level": 2}], "hitDie": "d8", "spellcasting": {
        "prepared": {"target": "progression.demo.prepared"},
        "slots": [{"level": 1, "progression": {"target": "progression.demo.slots"}}]
    }})
}
