use std::collections::BTreeMap;

use grimoria_compendium::{
    Relation,
    builder::{
        AbilityAssignment, AbilityMethod, Benefit, BuilderInput, CatalogEntry, ChoiceStep,
        EntryRef, ReplacementInput, SpellSchoolChoice, evaluate, evaluate_advancement,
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
        homebrew: false,
        selectable: true,
        operational: Default::default(),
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

fn casting_track(name: &str, maximums: &[u8]) -> [CatalogEntry; 2] {
    let resource = entry(
        &format!("resource.demo.{name}"),
        "demo.core",
        json!({"unit": "slots"}),
    );
    let mut progression = track(&format!("progression.demo.{name}"), maximums);
    progression.data["resource"] = json!({"target": resource.reference.entry_id});
    [progression, resource]
}

#[test]
fn school_exceptions_follow_the_acquired_slot_across_multiclass_levels_and_replacements() {
    let keeper = entry(
        "class.demo.keeper",
        "demo.core",
        json!({"hitDie": "d8", "levels": [{"level": 3, "subclasses": [{"target": "subclass.demo.indexer"}]}]}),
    );
    let indexer = entry(
        "subclass.demo.indexer",
        "demo.core",
        json!({
            "parent": {"target": keeper.reference.entry_id},
            "levels": [{"level": 3}],
            "spellcasting": {
                "ability": "int",
                "contribution": {"divisor": 3, "rounding": "down"},
                "known": {"target": "progression.demo.known"},
                "cantrips": {"target": "progression.demo.cantrips"},
                "fixedCantrips": [{"target": "spell.demo.lantern"}],
                "knownReplacement": true,
                "knownRepertoire": {
                    "schools": ["abjuration", "evocation"],
                    "unrestricted": [{"level": 3, "count": 1}, {"level": 8, "count": 1}]
                },
                "list": {"class": {"target": "class.demo.scholar"}},
                "slots": [
                    {"level": 1, "progression": {"target": "progression.demo.slots"}},
                    {"level": 2, "progression": {"target": "progression.demo.higher"}}
                ]
            }
        }),
    );
    let scholar = entry(
        "class.demo.scholar",
        "demo.core",
        json!({
            "hitDie": "d6",
            "spellcasting": {
                "known": {"target": "progression.demo.scholar-known"},
                "slots": [{"level": 1, "progression": {"target": "progression.demo.scholar-slots"}}],
                "contribution": {"divisor": 1, "rounding": "down"}
            }
        }),
    );
    let assigned = |name, rank, school| {
        let mut row = spell(name, rank, &scholar);
        row.data["school"] = json!(school);
        row
    };
    let shield = assigned("spell.demo.shield", 1, "abjuration");
    let flare = assigned("spell.demo.flare", 1, "evocation");
    let ember = assigned("spell.demo.ember", 1, "evocation");
    let seal = assigned("spell.demo.seal", 1, "abjuration");
    let mask = assigned("spell.demo.mask", 1, "illusion");
    let mirage = assigned("spell.demo.mirage", 1, "illusion");
    let wall = assigned("spell.demo.wall", 2, "abjuration");
    let mut lantern = assigned("spell.demo.lantern", 0, "illusion");
    lantern.reference.pack_id = "demo.core".into();
    let lamp = assigned("spell.demo.lamp", 0, "evocation");
    let later_lamp = assigned("spell.demo.later-lamp", 0, "illusion");
    let mut revised_scholar = scholar.clone();
    revised_scholar.reference.pack_version = "2.0.0".into();
    let mut revised_flare = flare.clone();
    revised_flare.reference.pack_version = "2.0.0".into();
    revised_flare
        .dependencies
        .insert("demo.core".into(), "2.0.0".into());
    let mut catalog = vec![
        keeper.clone(),
        indexer.clone(),
        scholar.clone(),
        revised_scholar,
        shield.clone(),
        flare.clone(),
        revised_flare.clone(),
        ember.clone(),
        seal.clone(),
        mask.clone(),
        mirage.clone(),
        wall.clone(),
        lantern.clone(),
        lamp.clone(),
        later_lamp.clone(),
    ];
    catalog.extend(casting_track("slots", &[0, 0, 2, 3, 3, 3, 4, 4]));
    catalog.extend(casting_track("higher", &[0, 0, 0, 0, 0, 0, 2, 2]));
    catalog.extend(casting_track("scholar-slots", &[2, 3]));
    catalog.extend([
        track("progression.demo.known", &[0, 0, 3, 4, 4, 4, 5, 6]),
        track("progression.demo.cantrips", &[0, 0, 2, 2, 2, 2, 3, 3]),
        track("progression.demo.scholar-known", &[1, 1]),
    ]);

    let mut build = BuilderInput {
        classes: [true, true, false, true, true, false, true, true, true, true]
            .into_iter()
            .map(|primary| if primary { &keeper } else { &scholar }.reference.clone())
            .collect(),
        ..BuilderInput::default()
    };
    let initial = evaluate(&catalog, &build);
    let scholar_choice = initial
        .choices
        .iter()
        .find(|row| row.source == scholar.reference && row.step == ChoiceStep::Spells)
        .unwrap();
    build
        .choices
        .insert(scholar_choice.id.clone(), vec![mask.reference.key()]);
    let subclass = initial.choices.iter().find(|row| row.subclass).unwrap();
    build
        .choices
        .insert(subclass.id.clone(), vec![indexer.reference.key()]);
    let result = evaluate(&catalog, &build);
    let group = |level, school| {
        result
            .choices
            .iter()
            .find(|row| row.level == level && row.spell_school_choice == Some(school))
            .unwrap()
    };
    use SpellSchoolChoice::{Restricted, Unrestricted};
    let normal = group(4, Restricted);
    let free = group(4, Unrestricted);
    let later = group(5, Restricted);
    let has = |group: &grimoria_compendium::builder::ChoiceView, entry: &CatalogEntry| {
        group
            .options
            .iter()
            .any(|option| option.entry.as_ref() == Some(&entry.reference))
    };
    assert_eq!(
        (normal.min, free.min, later.min, group(10, Unrestricted).min),
        (2, 1, 1, 1)
    );
    assert!(!has(normal, &mask));
    assert!(!has(normal, &wall));
    assert!(!has(normal, &revised_flare));
    assert!(has(free, &mask));
    assert!(has(group(9, Restricted), &wall));
    assert!(result.replacements.iter().all(|rule| rule.level != 6));
    let initial_cantrips = result
        .choices
        .iter()
        .find(|row| row.source == indexer.reference && row.level == 4 && row.label == "Trucchetti")
        .unwrap();
    let later_cantrips = result
        .choices
        .iter()
        .find(|row| row.source == indexer.reference && row.level == 9 && row.label == "Trucchetti")
        .unwrap();
    assert_eq!((initial_cantrips.min, later_cantrips.min), (1, 1));
    assert!(
        initial_cantrips
            .options
            .iter()
            .any(|option| option.id == lantern.reference.key() && !option.available)
    );

    build.choices.insert(
        normal.id.clone(),
        vec![shield.reference.key(), mask.reference.key()],
    );
    let invalid_gain = evaluate(&catalog, &build);
    assert_eq!(
        invalid_gain.retained_choices[&normal.id],
        [shield.reference.key()]
    );
    build.choices.insert(
        normal.id.clone(),
        vec![shield.reference.key(), flare.reference.key()],
    );
    build
        .choices
        .insert(free.id.clone(), vec![mask.reference.key()]);
    build
        .choices
        .insert(initial_cantrips.id.clone(), vec![lamp.reference.key()]);
    build
        .choices
        .insert(later_cantrips.id.clone(), vec![later_lamp.reference.key()]);
    build
        .choices
        .insert(later.id.clone(), vec![ember.reference.key()]);
    build
        .choices
        .insert(group(9, Restricted).id.clone(), vec![wall.reference.key()]);
    build.choices.insert(
        group(10, Unrestricted).id.clone(),
        vec![mask.reference.key()],
    );
    let first = result
        .replacements
        .iter()
        .find(|rule| rule.level == 5)
        .unwrap();
    let second = result
        .replacements
        .iter()
        .find(|rule| rule.level == 7)
        .unwrap();
    let replace = |choice_id: &str, old: &CatalogEntry, new: &CatalogEntry| ReplacementInput {
        choice_id: choice_id.to_owned(),
        old_option: old.reference.key(),
        new_option: new.reference.key(),
    };
    build
        .replacements
        .insert(first.id.clone(), replace(&normal.id, &shield, &mirage));
    let invalid = evaluate(&catalog, &build);
    assert!(!invalid.retained_replacements.contains_key(&first.id));
    assert!(
        invalid
            .issues
            .iter()
            .any(|issue| issue.path == first.id && issue.code == "invalid_replacement")
    );
    build
        .replacements
        .insert(first.id.clone(), replace(&free.id, &mask, &seal));
    build
        .replacements
        .insert(second.id.clone(), replace(&first.id, &seal, &mirage));

    let mut before_reacquisition = build.clone();
    before_reacquisition
        .choices
        .remove(&group(10, Unrestricted).id);
    let before_reacquisition = evaluate(&catalog, &before_reacquisition);
    let tracks = before_reacquisition.spell_selection_tracks;
    assert!(tracks[scholar_choice.selection_track.as_ref().unwrap()].contains(&mask.reference));
    assert!(!tracks[normal.selection_track.as_ref().unwrap()].contains(&mask.reference));

    let advanced = evaluate_advancement(&catalog, &build, 8);
    assert_eq!(advanced.retained_replacements.len(), 2);
    let rule = advanced
        .replacements
        .iter()
        .find(|rule| rule.id == second.id)
        .unwrap();
    let restriction = rule.school_restriction.as_ref().unwrap();
    assert!(restriction.unrestricted_candidates[&first.id].contains(&seal.reference.key()));
    assert!(
        !restriction
            .eligible_options
            .contains(&mirage.reference.key())
    );
    let repertoire = &advanced.spell_selection_tracks[normal.selection_track.as_ref().unwrap()];
    assert_eq!(repertoire.len(), 6);
    assert!(repertoire.contains(&mirage.reference));
    assert!(repertoire.contains(&mask.reference));
    assert!(!repertoire.contains(&seal.reference));
    assert!(advanced.references.contains(&seal.reference));
    let cantrips =
        &advanced.spell_selection_tracks[initial_cantrips.selection_track.as_ref().unwrap()];
    assert_eq!(cantrips.len(), 3);
    assert!(cantrips.contains(&lantern.reference));
    assert_eq!(
        advanced
            .granted_spells
            .iter()
            .filter(|spell| spell.entry == lantern.reference)
            .count(),
        1
    );
}

#[test]
fn cantrip_replacement_preserves_fixed_spells_and_other_tracks_during_advancement() {
    let primary = entry(
        "class.demo.keeper",
        "demo.core",
        json!({"hitDie": "d8", "levels": [{"level": 3, "subclasses": [{"target": "subclass.demo.indexer"}]}]}),
    );
    let scholar = entry(
        "class.demo.scholar",
        "demo.core",
        json!({"hitDie": "d6", "spellcasting": {"cantrips": {"target": "progression.demo.scholar-cantrips"}}}),
    );
    let indexer = entry(
        "subclass.demo.indexer",
        "demo.core",
        json!({
            "parent": {"target": primary.reference.entry_id},
            "levels": [{"level": 3}],
            "spellcasting": {
                "ability": "int",
                "cantrips": {"target": "progression.demo.cantrips"},
                "cantripReplacement": true,
                "fixedCantrips": [{"target": "spell.demo.lantern"}],
                "prepared": {"target": "progression.demo.prepared"},
                "preparedReplacement": true,
                "list": {"class": {"target": scholar.reference.entry_id}},
                "slots": [{"level": 1, "progression": {"target": "progression.demo.slots"}}]
            }
        }),
    );
    let mut lantern = spell("spell.demo.lantern", 0, &scholar);
    lantern.reference.pack_id = "demo.core".into();
    let old = spell("spell.demo.candle", 0, &scholar);
    let new = spell("spell.demo.torch", 0, &scholar);
    let ward = spell("spell.demo.ward", 1, &scholar);
    let veil = spell("spell.demo.veil", 1, &scholar);
    let mut retired_print = new.clone();
    retired_print.reference.pack_version = "0.9.0".into();
    retired_print.selectable = false;
    let mut catalog = vec![
        primary.clone(),
        scholar.clone(),
        indexer.clone(),
        lantern.clone(),
        old.clone(),
        new.clone(),
        ward.clone(),
        veil.clone(),
        retired_print.clone(),
        track("progression.demo.cantrips", &[0, 0, 2, 2, 2]),
        track("progression.demo.prepared", &[0, 0, 1, 1, 1]),
        track("progression.demo.scholar-cantrips", &[1]),
    ];
    catalog.extend(casting_track("slots", &[0, 0, 2, 3, 3]));
    let mut build = BuilderInput {
        classes: [&primary, &primary, &primary, &scholar, &primary, &primary]
            .into_iter()
            .map(|class| class.reference.clone())
            .collect(),
        ..BuilderInput::default()
    };
    let initial = evaluate(&catalog, &build);
    let subclass = initial.choices.iter().find(|row| row.subclass).unwrap();
    build
        .choices
        .insert(subclass.id.clone(), vec![indexer.reference.key()]);

    let offered = evaluate(&catalog, &build);
    let cantrips = offered
        .choices
        .iter()
        .find(|row| row.source == indexer.reference && row.label == "Trucchetti")
        .unwrap();
    let prepared = offered
        .choices
        .iter()
        .find(|row| row.source == indexer.reference && row.label == "Incantesimi preparati")
        .unwrap();
    let other = offered
        .choices
        .iter()
        .find(|row| row.source == scholar.reference && row.label == "Trucchetti")
        .unwrap();
    assert_eq!(cantrips.min, 1);
    for (choice, selection) in [(cantrips, &old), (prepared, &ward), (other, &old)] {
        build
            .choices
            .insert(choice.id.clone(), vec![selection.reference.key()]);
    }
    let evaluated = evaluate(&catalog, &build);
    let cantrip_track = cantrips.selection_track.as_ref();
    let swap = evaluated
        .replacements
        .iter()
        .find(|row| row.level == 5 && row.selection_track.as_ref() == cantrip_track)
        .unwrap();
    let swap_spells = evaluated
        .replacements
        .iter()
        .find(|row| row.level == 5 && row.selection_track == prepared.selection_track)
        .unwrap();
    assert_eq!(
        evaluated
            .replacements
            .iter()
            .filter(|row| row.selection_track.as_ref() == cantrip_track)
            .map(|row| row.level)
            .collect::<Vec<_>>(),
        [5, 6]
    );
    assert_eq!(swap.candidates.len(), 1);
    assert_eq!(swap.candidates[0].id, cantrips.id);
    assert_eq!(swap.candidates[0].options[0].id, old.reference.key());
    assert!(
        swap.options
            .iter()
            .any(|row| row.id == lantern.reference.key() && !row.available)
    );
    assert!(
        swap.options
            .iter()
            .all(|row| row.spell_level == Some(0) && row.id != retired_print.reference.key())
    );

    let replace = |choice: &str, previous: &CatalogEntry, next: &CatalogEntry| ReplacementInput {
        choice_id: choice.to_owned(),
        old_option: previous.reference.key(),
        new_option: next.reference.key(),
    };
    for denied in [
        replace(&cantrips.id, &lantern, &new),
        replace(&cantrips.id, &old, &lantern),
        replace(&other.id, &old, &new),
        replace(&cantrips.id, &old, &veil),
        replace(&cantrips.id, &old, &retired_print),
    ] {
        let mut attempt = build.clone();
        attempt.replacements.insert(swap.id.clone(), denied);
        assert!(
            !evaluate_advancement(&catalog, &attempt, 4)
                .retained_replacements
                .contains_key(&swap.id)
        );
    }

    build
        .replacements
        .insert(swap.id.clone(), replace(&cantrips.id, &old, &new));
    build
        .replacements
        .insert(swap_spells.id.clone(), replace(&prepared.id, &ward, &veil));
    let changed = evaluate_advancement(&catalog, &build, 4);
    let chosen = &changed.spell_selection_tracks[cantrip_track.unwrap()];
    assert_eq!(
        chosen,
        &std::collections::BTreeSet::from([lantern.reference.clone(), new.reference.clone()])
    );
    assert!(
        changed.spell_selection_tracks[other.selection_track.as_ref().unwrap()]
            .contains(&old.reference)
    );
    for spell in [&old, &new, &ward, &veil, &lantern] {
        assert!(changed.references.contains(&spell.reference));
    }
    assert_eq!(changed.applied_replacements.len(), 2);
    let later = changed
        .replacements
        .iter()
        .find(|row| row.level == 6 && row.selection_track.as_ref() == cantrip_track)
        .unwrap();
    build
        .replacements
        .insert(later.id.clone(), replace(&swap.id, &new, &old));
    let replayed = evaluate_advancement(&catalog, &build, 5);
    let chosen = &replayed.spell_selection_tracks[cantrip_track.unwrap()];
    assert!(chosen.contains(&old.reference) && chosen.contains(&lantern.reference));
    assert!(!chosen.contains(&new.reference));
    assert_eq!(replayed.applied_replacements.len(), 3);

    let old_definition = catalog
        .iter_mut()
        .find(|row| row.reference == indexer.reference)
        .unwrap();
    old_definition.data["spellcasting"]
        .as_object_mut()
        .unwrap()
        .remove("cantripReplacement");
    let classic = evaluate(&catalog, &build);
    assert!(
        classic
            .replacements
            .iter()
            .all(|row| row.selection_track.as_ref() != cantrip_track)
    );
    assert!(!classic.retained_replacements.contains_key(&swap.id));
    assert!(classic.retained_replacements.contains_key(&swap_spells.id));
}

#[test]
fn spellbook_choices_obey_class_slots_and_preparation_uses_the_book() {
    let class = entry(
        "class.demo.scholar",
        "demo.core",
        json!({
            "hitDie": "d8",
            "levels": [{"level": 1}, {"level": 2}, {"level": 3}],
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
    let mut catalog = vec![
        class.clone(),
        light,
        motion.clone(),
        sound,
        gravity.clone(),
        hidden,
        unrelated,
        track("progression.demo.cantrips", &[3, 3, 3]),
        track("progression.demo.book", &[6, 8, 10]),
        track("progression.demo.prepared", &[4, 5, 6]),
        track("progression.demo.slots", &[2, 3, 4]),
        track("progression.demo.higher", &[0, 0, 2]),
    ];
    catalog.extend((0..8).map(|id| spell(&format!("spell.demo.formula-{id}"), 1, &class)));
    catalog.extend((0..2).map(|id| spell(&format!("spell.demo.spark-{id}"), 0, &class)));
    let mut build = BuilderInput {
        classes: vec![class.reference.clone(); 3],
        ..BuilderInput::default()
    };
    let before = evaluate(&catalog, &build);
    let book_one = before
        .choices
        .iter()
        .find(|row| row.level == 1 && row.label == "Libro degli incantesimi")
        .unwrap();
    assert_eq!(book_one.min, 6);
    assert_eq!(book_one.step, ChoiceStep::Spells);
    assert_eq!(
        book_one.selection_track.as_deref(),
        Some("class.demo.scholar@demo.core@1.0.0@1/spellbook")
    );
    assert_eq!(
        book_one.options.iter().filter(|row| row.available).count(),
        10
    );
    assert!(
        book_one
            .options
            .iter()
            .all(|row| row.entry.as_ref() != Some(&gravity.reference))
    );
    let other_book_groups = before
        .choices
        .iter()
        .filter(|row| row.level > 1 && row.label == "Libro degli incantesimi")
        .collect::<Vec<_>>();
    assert_eq!(
        other_book_groups
            .iter()
            .map(|group| group.min)
            .collect::<Vec<_>>(),
        [2, 2]
    );
    let book_three = other_book_groups[1];
    assert!(
        book_three
            .options
            .iter()
            .any(|row| row.entry.as_ref() == Some(&gravity.reference) && row.available)
    );
    assert!(
        book_three
            .options
            .iter()
            .any(|row| row.entry.as_ref() == Some(&motion.reference) && row.available)
    );
    let projected = serde_json::to_value(book_three).unwrap();
    assert_eq!(projected["spellPurpose"], "book");
    assert_eq!(projected["sourceName"], "scholar");
    assert_eq!(
        projected["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|option| option["id"] == gravity.reference.key())
            .unwrap()["spellLevel"],
        2
    );
    let cantrips = before
        .choices
        .iter()
        .filter(|row| row.label == "Trucchetti")
        .collect::<Vec<_>>();
    assert_eq!(cantrips.len(), 1);
    assert_eq!(cantrips[0].min, 3);
    let prepared_one = before
        .choices
        .iter()
        .find(|row| row.level == 1 && row.label == "Incantesimi preparati")
        .unwrap();
    assert_eq!(prepared_one.min, 4);
    assert!(prepared_one.options.iter().all(|row| !row.available));
    let mut book = vec![motion.reference.key()];
    book.extend((0..5).map(|id| format!("spell.demo.formula-{id}@demo.expansion@1.0.0@1")));
    build.choices.insert(book_one.id.clone(), book);
    build.choices.insert(
        prepared_one.id.clone(),
        vec!["spell.demo.sound@demo.expansion@1.0.0@1".into()],
    );
    let after = evaluate(&catalog, &build);
    assert!(!after.retained_choices.contains_key(&prepared_one.id));
    assert!(
        after
            .issues
            .iter()
            .any(|issue| issue.path == prepared_one.id && issue.code == "prerequisite")
    );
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
        6
    );
    assert!(
        prepared_one
            .options
            .iter()
            .any(|row| row.entry.as_ref() == Some(&motion.reference) && row.available)
    );
    let book_three = after
        .choices
        .iter()
        .find(|row| row.id == book_three.id)
        .unwrap();
    assert!(
        book_three
            .options
            .iter()
            .all(|row| row.entry.as_ref() != Some(&motion.reference) || !row.available)
    );
}

#[test]
fn fixed_origin_spells_are_projected_even_without_choices() {
    let species = entry(
        "species.demo.lantern",
        "demo.core",
        json!({"grants": [{"kind": "entry", "entry": {"target": "spell.demo.spark"}}]}),
    );
    let spark = entry("spell.demo.spark", "demo.core", json!({"level": 0}));
    let build = BuilderInput {
        species: Some(species.reference.clone()),
        ..BuilderInput::default()
    };
    let result = evaluate(&[species, spark], &build);
    assert!(result.choices.is_empty());
    let view = serde_json::to_value(result).unwrap();
    assert_eq!(view["grantedSpells"][0]["spellLevel"], 0);
    assert_eq!(view["grantedSpells"][0]["name"], "spark");
    assert_eq!(view["grantedSpells"][0]["sourceName"], "lantern");
}

#[test]
fn older_manual_choices_retain_explicitly_known_spells() {
    let species = entry(
        "species.demo.lantern",
        "official.demo",
        json!({
            "choices": [{
                "id": "spell-1-known-1", "min": 1, "max": 1,
            "options": [{"id": "spark", "grants": [
                {"kind": "entry", "entry": {"target": "spell.demo.spark"}}
            ]}]
            }]
        }),
    );
    let spark = entry("spell.demo.spark", "official.demo", json!({"level": 1}));
    let mut build = BuilderInput {
        species: Some(species.reference.clone()),
        ..BuilderInput::default()
    };
    let catalog = [species, spark];
    let first = evaluate(&catalog, &build);
    let group = &first.choices[0];
    assert_eq!(group.options[0].spell_level, Some(1));
    assert!(group.options[0].entry.is_some());
    build.choices.insert(group.id.clone(), vec!["spark".into()]);
    let reopened = evaluate(&catalog, &build);
    assert_eq!(reopened.retained_choices[&group.id], ["spark"]);
    assert!(reopened.granted_spells.is_empty());
    assert_eq!(
        reopened.choices[0].spell_purpose,
        Some(grimoria_compendium::builder::SpellPurpose::Known)
    );
}

#[test]
fn a_subclass_spellbook_choice_feeds_its_owning_class_preparation() {
    let caster = entry(
        "class.demo.scribe",
        "demo.core",
        json!({
            "hitDie":"d6", "subclassLevel":3,
            "spellcasting": {
                "spellbook":{"target":"progression.demo.book"},
                "prepared":{"target":"progression.demo.prepared"},
                "slots":[
                    {"level":1,"progression":{"target":"progression.demo.lower"}},
                    {"level":2,"progression":{"target":"progression.demo.higher"}}
                ]
            }
        }),
    );
    let subclass = entry(
        "subclass.demo.calligrapher",
        "demo.core",
        json!({
            "parent":{"target":"class.demo.scribe"},
            "levels":[{"level":3, "choices":[{
                "id":"school", "min":1, "max":1, "spellPurpose":"book",
                "options":[
                    {"id":"spark","entry":{"target":"spell.demo.spark"}},
                    {"id":"mark","entry":{"target":"spell.demo.mark"}},
                    {"id":"seal","entry":{"target":"spell.demo.seal"}},
                    {"id":"wall","entry":{"target":"spell.demo.wall"}},
                    {"id":"alien","entry":{"target":"spell.demo.alien"}}
                ]
            }]}]
        }),
    );
    let mut catalog = vec![
        caster.clone(),
        subclass.clone(),
        track("progression.demo.book", &[1, 1, 1]),
        track("progression.demo.prepared", &[0, 0, 1]),
        track("progression.demo.lower", &[2, 3, 4]),
        track("progression.demo.higher", &[0, 0, 2]),
        entry("spell.demo.alien", "demo.core", json!({"level":2})),
    ];
    for (name, rank) in [("spark", 0), ("mark", 1), ("seal", 2), ("wall", 3)] {
        let mut row = spell(&format!("spell.demo.{name}"), rank, &caster);
        row.reference.pack_id = "demo.core".into();
        catalog.push(row);
    }
    let mut build = BuilderInput {
        classes: vec![caster.reference.clone(); 3],
        ..BuilderInput::default()
    };
    let first = evaluate(&catalog, &build);
    let subclass_choice = first.choices.iter().find(|row| row.subclass).unwrap();
    let initial_book = first
        .choices
        .iter()
        .find(|row| row.spell_purpose == Some(grimoria_compendium::builder::SpellPurpose::Book))
        .unwrap();
    let known_mark = initial_book
        .options
        .iter()
        .find(|option| option.name == "mark")
        .unwrap();
    build.choices = [
        (subclass_choice.id.clone(), vec![subclass.reference.key()]),
        (initial_book.id.clone(), vec![known_mark.id.clone()]),
    ]
    .into();
    let second = evaluate(&catalog, &build);
    let school = second
        .choices
        .iter()
        .find(|row| row.source == subclass.reference)
        .unwrap();
    let prepared = second
        .choices
        .iter()
        .find(|row| row.spell_purpose == Some(grimoria_compendium::builder::SpellPurpose::Prepared))
        .unwrap();
    let seal = prepared
        .options
        .iter()
        .find(|option| option.name == "seal")
        .unwrap();
    build.choices.insert(school.id.clone(), vec!["seal".into()]);
    build
        .choices
        .insert(prepared.id.clone(), vec![seal.id.clone()]);
    let finished = evaluate(&catalog, &build);
    assert_eq!(
        finished.retained_choices.get(&prepared.id),
        Some(&vec![seal.id.clone()])
    );
    assert_eq!(
        finished.retained_choices.get(&school.id),
        Some(&vec!["seal".into()])
    );
    assert_eq!(school.selection_track, initial_book.selection_track);
    assert_eq!(
        school
            .options
            .iter()
            .map(|option| (option.id.as_str(), option.available))
            .collect::<Vec<_>>(),
        [("mark", false), ("seal", true)]
    );
    for denied in ["spark", "mark", "wall", "alien"] {
        build.choices.insert(school.id.clone(), vec![denied.into()]);
        let rejected = evaluate(&catalog, &build);
        assert!(
            !rejected.retained_choices.contains_key(&school.id),
            "{denied}"
        );
        assert!(
            !rejected.retained_choices.contains_key(&prepared.id),
            "{denied}"
        );
    }
}

#[test]
fn a_later_automatic_spell_frees_its_historical_preparation_slot() {
    let caster = entry(
        "class.demo.scout",
        "demo.core",
        json!({
            "hitDie":"d10",
            "levels":[{
                "level":2, "grants":[{
                    "kind":"entry", "entry":{"target":"spell.demo.track"},
                    "preparedFor":{"target":"class.demo.scout"}
                }]
            }],
            "spellcasting":{
                "prepared":{"target":"progression.demo.prepared"},
                "preparedReplacement":true,
                "slots":[{"level":1,"progression":{"target":"progression.demo.lower"}}]
            }
        }),
    );
    let mut automatic = spell("spell.demo.track", 1, &caster);
    automatic.reference.pack_id = "demo.core".into();
    let filler = spell("spell.demo.shelter", 1, &caster);
    let catalog = [
        caster.clone(),
        automatic.clone(),
        filler.clone(),
        track("progression.demo.prepared", &[1, 1]),
        track("progression.demo.lower", &[2, 2]),
    ];
    let mut build = BuilderInput {
        classes: vec![caster.reference.clone()],
        ..BuilderInput::default()
    };
    let original = evaluate(&catalog, &build).choices[0].id.clone();
    build
        .choices
        .insert(original.clone(), vec![automatic.reference.key()]);
    let frozen = evaluate(&catalog, &build);
    assert!(frozen.always_prepared_spells.is_empty());
    assert_eq!(
        frozen.retained_choices[&original],
        [automatic.reference.key()]
    );

    build.classes.push(caster.reference.clone());
    let draft = evaluate(&catalog, &build);
    let advanced = grimoria_compendium::builder::evaluate_advancement(&catalog, &build, 1);
    for result in [&draft, &advanced] {
        let refill = result
            .choices
            .iter()
            .find(|row| row.level == 2 && row.min == 1)
            .expect("preparation slot to refill at level 2");
        assert_eq!(
            result.retained_choices[&original],
            [automatic.reference.key()]
        );
        assert!(
            result
                .issues
                .iter()
                .any(|issue| issue.path == refill.id && issue.code == "required_choices")
        );
        assert!(
            refill
                .options
                .iter()
                .any(|row| row.entry == Some(filler.reference.clone()) && row.available)
        );
        assert!(
            refill
                .options
                .iter()
                .all(|row| row.entry != Some(automatic.reference.clone()) || !row.available)
        );
        assert!(
            result
                .replacements
                .iter()
                .all(|rule| rule.candidates.is_empty())
        );
    }
    let refill_id = draft
        .choices
        .iter()
        .find(|row| row.level == 2 && row.min == 1)
        .unwrap()
        .id
        .clone();
    build
        .choices
        .insert(refill_id.clone(), vec![filler.reference.key()]);
    let resolved = grimoria_compendium::builder::evaluate_advancement(&catalog, &build, 1);
    assert_eq!(
        resolved.retained_choices[&refill_id],
        [filler.reference.key()]
    );
    assert_eq!(
        resolved.retained_choices[&original],
        [automatic.reference.key()]
    );

    // A prior release allowed the duplicate. Reading that frozen history
    // keeps it intact, and the next voluntary level can recover the slot once.
    build.choices.remove(&refill_id);
    let legacy = grimoria_compendium::builder::evaluate_advancement(&catalog, &build, 2);
    assert!(!legacy.choices.iter().any(|row| row.id == refill_id));
    assert!(!legacy.always_prepared_spells[0].releases_preparation);
    build.classes.push(caster.reference.clone());
    let restricted_catalog = catalog
        .iter()
        .filter(|entry| entry.reference != filler.reference)
        .cloned()
        .collect::<Vec<_>>();
    let restricted =
        grimoria_compendium::builder::evaluate_advancement(&restricted_catalog, &build, 2);
    assert!(!restricted.choices.iter().any(|row| row.level == 3));
    let new_level = grimoria_compendium::builder::evaluate_advancement(&catalog, &build, 2);
    let recovered = new_level
        .choices
        .iter()
        .find(|row| row.level == 3 && row.min == 1)
        .expect("older confirmed build can recover its slot at the next level");
    build
        .choices
        .insert(recovered.id.clone(), vec![filler.reference.key()]);
    build.classes.push(caster.reference.clone());
    let next = grimoria_compendium::builder::evaluate_advancement(&catalog, &build, 3);
    assert_eq!(
        next.retained_choices[&recovered.id],
        [filler.reference.key()]
    );
    assert!(!next.choices.iter().any(|row| row.level == 4));
}

#[test]
fn multiclass_casting_slots_do_not_raise_either_preparation_ceiling() {
    let ranger = entry(
        "class.demo.scout",
        "demo.core",
        json!({
            "hitDie": "d10",
            "levels": [{"level": 1, "grants": [{
                "kind": "entry", "entry": {"target": "spell.demo.guidance"},
                "preparedFor": {"target": "class.demo.scout"}
            }]}],
            "spellcasting": {
                "prepared": {"target": "progression.demo.scout-prepared"},
                "contribution": {"divisor": 2, "rounding": "up"},
                "slots": [
                    {"level": 1, "progression": {"target": "progression.demo.scout-slots"}},
                    {"level": 2, "progression": {"target": "progression.demo.scout-higher"}}
                ]
            }
        }),
    );
    let sorcerer = entry(
        "class.demo.shaper",
        "demo.core",
        json!({
            "hitDie": "d6",
            "spellcasting": {
                "cantrips": {"target": "progression.demo.shaper-cantrips"},
                "prepared": {"target": "progression.demo.shaper-prepared"},
                "contribution": {"divisor": 1, "rounding": "up"},
                "slots": [
                    {"level": 1, "progression": {"target": "progression.demo.shaper-slots"}},
                    {"level": 2, "progression": {"target": "progression.demo.shaper-higher"}}
                ]
            }
        }),
    );
    let pact = entry(
        "class.demo.binder",
        "demo.core",
        json!({
            "hitDie": "d8",
            "spellcasting": {
                "prepared": {"target": "progression.demo.binder-prepared"},
                "pact": {
                    "count": {"target": "progression.demo.binder-count"},
                    "level": {"target": "progression.demo.binder-level"}
                }
            }
        }),
    );
    let mut automatic = entry("spell.demo.guidance", "demo.core", json!({"level": 1}));
    automatic.relations = [&ranger, &sorcerer]
        .into_iter()
        .map(|class| Relation {
            kind: "addToSpellList".into(),
            target: class.reference.entry_id.clone(),
        })
        .collect();
    let mut catalog = vec![
        ranger.clone(),
        sorcerer.clone(),
        pact.clone(),
        automatic.clone(),
        track("progression.demo.scout-prepared", &[2, 3, 4, 5, 6]),
        track("progression.demo.shaper-prepared", &[2, 4, 6]),
        track("progression.demo.shaper-cantrips", &[4, 4, 4]),
        track("progression.demo.binder-prepared", &[1]),
    ];
    for (name, counts) in [
        ("scout-slots", &[2, 2, 3, 3, 4][..]),
        ("scout-higher", &[0, 0, 0, 0, 2]),
        ("shaper-slots", &[2, 3, 4]),
        ("shaper-higher", &[0, 0, 2]),
        ("binder-count", &[2]),
        ("binder-level", &[1]),
    ] {
        catalog.extend(casting_track(name, counts));
    }
    for (class, tag) in [(&ranger, "field"), (&sorcerer, "shaped"), (&pact, "bound")] {
        catalog.extend((0..=3).map(|rank| spell(&format!("spell.demo.{tag}-{rank}"), rank, class)));
    }
    let mut build = BuilderInput {
        classes: vec![ranger.reference.clone(); 5],
        ..BuilderInput::default()
    };
    let r5 = evaluate(&catalog, &build);
    let ranger_quota = |level| r5.choices.iter().find(|row| row.level == level).unwrap();
    assert_eq!(ranger_quota(1).min, 2);
    assert_eq!(r5.always_prepared_spells[0].entry, automatic.reference);
    assert!(
        ranger_quota(1)
            .options
            .iter()
            .any(|option| option.entry == Some(automatic.reference.clone()) && !option.available)
    );
    let late = ranger_quota(5);
    assert_eq!(late.max, 1);
    assert!(
        late.options
            .iter()
            .any(|option| option.spell_level == Some(1) && option.available)
    );
    assert!(
        late.options
            .iter()
            .any(|option| option.spell_level == Some(2) && option.available)
    );
    build.choices.insert(
        late.id.clone(),
        vec![
            late.options
                .iter()
                .find(|option| option.available && option.spell_level == Some(1))
                .unwrap()
                .id
                .clone(),
        ],
    );
    assert_eq!(
        evaluate(&catalog, &build).retained_choices[&late.id].len(),
        1
    );

    build.classes = [
        vec![ranger.reference.clone(); 4],
        vec![sorcerer.reference.clone(); 3],
        vec![pact.reference.clone()],
    ]
    .concat();
    build.choices.clear();
    let mixed = evaluate(&catalog, &build);
    let choices = |class: &CatalogEntry, purpose| {
        mixed
            .choices
            .iter()
            .filter(|row| row.source == class.reference && row.spell_purpose == Some(purpose))
            .collect::<Vec<_>>()
    };
    use grimoria_compendium::builder::SpellPurpose::{Cantrips, Prepared};
    let ranger_choices = choices(&ranger, Prepared);
    let shaper_choices = choices(&sorcerer, Prepared);
    let pact_choices = choices(&pact, Prepared);
    assert_eq!(ranger_choices.iter().map(|row| row.max).sum::<usize>(), 5);
    assert_eq!(shaper_choices.iter().map(|row| row.max).sum::<usize>(), 6);
    assert_eq!(choices(&sorcerer, Cantrips)[0].max, 4);
    assert!(
        ranger_choices
            .iter()
            .chain(&pact_choices)
            .flat_map(|row| &row.options)
            .all(|option| option.spell_level == Some(1))
    );
    assert!(
        shaper_choices
            .iter()
            .flat_map(|row| &row.options)
            .all(|option| matches!(option.spell_level, Some(1 | 2)))
    );
    assert!(
        shaper_choices[0]
            .options
            .iter()
            .any(|option| option.entry == Some(automatic.reference.clone()) && option.available)
    );
    let slots = mixed
        .stats
        .resources
        .iter()
        .filter_map(|row| {
            row.spell_level
                .map(|level| (row.key.as_str(), level, row.maximum))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        slots,
        [
            ("pact-magic.slots", 1, 2),
            ("spell-slots.1", 1, 4),
            ("spell-slots.2", 2, 3),
            ("spell-slots.3", 3, 2)
        ]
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
    let catalog = [
        class.clone(),
        light.clone(),
        motion.clone(),
        sound.clone(),
        gravity,
        track("progression.demo.cantrips", &[1, 1]),
        track("progression.demo.prepared", &[1, 1]),
        track("progression.demo.slots", &[2, 3]),
        track("progression.demo.higher", &[0, 1]),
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
    assert_eq!(replacement.options.len(), 3);
    assert!(
        replacement
            .options
            .iter()
            .any(|option| option.spell_level == Some(2) && option.available)
    );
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

#[test]
fn repeatable_feat_enforces_each_allocation_against_the_current_score() {
    let class = entry(
        "class.demo.guard",
        "demo.core",
        json!({
            "hitDie": "d10",
            "levels": [{"level": 1}, {"level": 2, "featChoices": [
                {"id": "training", "anyEligible": true}
            ]}, {"level": 3, "featChoices": [{"id": "training", "anyEligible": true}]}]
        }),
    );
    let bonus = |ability: &str, value: u8| {
        json!({"kind": "modifier", "modifier": {
            "stat": format!("ability.{ability}"), "operation": "add", "value": value
        }})
    };
    let feat = entry(
        "feat.demo.training",
        "demo.core",
        json!({"repeatable": true, "choices": [{
            "id": "scores", "min": 1, "max": 1, "abilityIncreaseCap": 20,
            "options": [
                {"id": "twice-strength", "grants": [bonus("str", 2)]},
                {"id": "split", "grants": [bonus("str", 1), bonus("dex", 1)]},
                {"id": "twice-dexterity", "grants": [bonus("dex", 2)]}
            ]
        }]}),
    );
    let alternative = entry("feat.demo.other", "demo.core", json!({}));
    let catalog = [class.clone(), feat.clone(), alternative.clone()];
    let mut build = BuilderInput {
        classes: vec![class.reference; 3],
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::PhysicalRolls,
            scores: ["str", "dex", "con", "int", "wis", "cha"]
                .into_iter()
                .zip([18, 12, 12, 12, 12, 12])
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        }),
        ..BuilderInput::default()
    };
    let initial = evaluate(&catalog, &build);
    for slot in initial.choices.iter().filter(|row| row.label == "Talento") {
        assert!(slot.options.iter().any(|option| {
            option.entry.as_ref() == Some(&alternative.reference) && option.available
        }));
        build
            .choices
            .insert(slot.id.clone(), vec![feat.reference.key()]);
    }
    let acquisition_ids: Vec<_> = evaluate(&catalog, &build)
        .choices
        .into_iter()
        .filter(|row| row.label == "scores")
        .map(|choice| choice.id)
        .collect();
    assert_eq!(acquisition_ids.len(), 2);
    build
        .choices
        .insert(acquisition_ids[0].clone(), vec!["twice-strength".into()]);
    build
        .choices
        .insert(acquisition_ids[1].clone(), vec!["split".into()]);
    let rejected = evaluate(&catalog, &build);
    assert_eq!(rejected.stats.values["ability.str"].value, 20.0);
    assert_eq!(rejected.stats.values["ability.dex"].value, 12.0);
    assert!(
        rejected.issues.iter().any(|issue| {
            issue.path == acquisition_ids[1] && issue.code == "ability_increase_cap"
        })
    );
    let first = rejected
        .choices
        .iter()
        .find(|row| row.id == acquisition_ids[0])
        .unwrap();
    assert!(
        first
            .options
            .iter()
            .any(|option| option.id == "split" && option.available)
    );

    build
        .choices
        .insert(acquisition_ids[1].clone(), vec!["twice-dexterity".into()]);
    let accepted = evaluate(&catalog, &build);
    assert_eq!(accepted.stats.values["ability.str"].value, 20.0);
    assert_eq!(accepted.stats.values["ability.dex"].value, 14.0);
    assert_eq!(accepted.retained_choices, build.choices);
}

#[test]
fn a_new_release_does_not_make_an_existing_nonrepeatable_feat_available_again() {
    use grimoria_compendium::builder::evaluate_advancement;

    let class = entry(
        "class.demo.guard",
        "demo.core",
        json!({
            "hitDie": "d10",
            "levels": [{"level": 1}, {"level": 2, "featChoices": [
                {"id": "training", "anyEligible": true}
            ]}, {"level": 3, "featChoices": [{"id": "training", "anyEligible": true}]}]
        }),
    );
    let mut previous = entry("feat.demo.warden", "demo.core", json!({}));
    let mut next = previous.clone();
    next.reference.pack_version = "2.0.0".into();
    next.reference.revision = 2;
    let distinct = entry("feat.legacy.warden", "demo.other", json!({}));
    let mut build = BuilderInput {
        classes: vec![class.reference.clone(); 3],
        ..BuilderInput::default()
    };
    let initial = evaluate(&[class.clone(), previous.clone()], &build);
    let acquired_at = initial
        .choices
        .iter()
        .find(|group| group.level == 2 && group.label == "Talento")
        .unwrap();
    build
        .choices
        .insert(acquired_at.id.clone(), vec![previous.reference.key()]);
    build
        .historical_references
        .insert(previous.reference.clone());
    previous.selectable = false;

    let replay = evaluate_advancement(
        &[class, previous.clone(), next.clone(), distinct.clone()],
        &build,
        2,
    );
    assert_eq!(replay.retained_choices, build.choices);
    let slot = replay
        .choices
        .iter()
        .find(|group| group.level == 3 && group.label == "Talento")
        .unwrap();
    let candidate = |reference: &EntryRef| {
        slot.options
            .iter()
            .find(|option| option.entry.as_ref() == Some(reference))
            .unwrap()
    };
    assert!(!candidate(&next.reference).available);
    assert!(candidate(&distinct.reference).available);
}

fn feat_ability_fixture(
    edition: &str,
    data: Value,
    strength: i32,
) -> ([CatalogEntry; 2], BuilderInput) {
    let mut class = entry(
        "class.demo.guard",
        "demo.core",
        json!({
            "hitDie": "d10",
            "modifiers": [{"stat": "ability.str", "operation": "add", "value": strength - 18}],
            "levels": [{"level": 1}, {"level": 2, "featChoices": [{"id": "training", "anyEligible": true}]}]
        }),
    );
    let mut feat = entry("feat.demo.training", "demo.core", data);
    class.edition = edition.into();
    feat.edition = edition.into();
    let mut input = BuilderInput {
        classes: vec![class.reference.clone(); 2],
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::PhysicalRolls,
            scores: ["str", "dex", "con", "int", "wis", "cha"]
                .into_iter()
                .map(|name| (name.to_owned(), 18))
                .collect(),
        }),
        ..BuilderInput::default()
    };
    let feat_key = feat.reference.key();
    let catalog = [class, feat];
    let result = evaluate(&catalog, &input);
    let slot = result
        .choices
        .iter()
        .find(|row| row.label == "Talento")
        .unwrap();
    input.choices.insert(slot.id.clone(), vec![feat_key]);
    (catalog, input)
}

#[test]
fn declared_feat_ability_cap_enforces_the_normal_choice_without_lowering_scores() {
    let feat = json!({
        "abilityIncreaseCap": 20,
        "abilityOptions": [{"abilities": ["str", "dex"], "choose": 1, "increase": 1}]
    });
    assert!(grimoria_compendium::domain_schema::validate_data("feat", &feat, "").is_empty());
    assert!(!grimoria_compendium::domain_schema::validate_data("background", &feat, "").is_empty());
    for edition in ["2014", "2024"] {
        for strength in [19, 20, 21] {
            let (catalog, mut input) = feat_ability_fixture(edition, feat.clone(), strength);
            let initial = evaluate(&catalog, &input);
            let choice = initial
                .choices
                .iter()
                .find(|row| row.id.ends_with("/ability-increase-1"))
                .unwrap();
            assert_eq!(
                choice
                    .options
                    .iter()
                    .find(|option| option.id == "str")
                    .unwrap()
                    .available,
                strength == 19
            );
            input.choices.insert(choice.id.clone(), vec!["str".into()]);
            let result = evaluate(&catalog, &input);
            let accepted = strength == 19;
            assert_eq!(
                result.stats.values["ability.str"].value,
                f64::from(if accepted { strength + 1 } else { strength })
            );
            assert_eq!(result.retained_choices.contains_key(&choice.id), accepted);
            assert_eq!(
                result
                    .issues
                    .iter()
                    .any(|issue| issue.path == choice.id && issue.code == "ability_increase_cap"),
                !accepted
            );

            input.choices.insert(choice.id.clone(), vec!["dex".into()]);
            let changed = evaluate(&catalog, &input);
            assert_eq!(
                changed.stats.values["ability.str"].value,
                f64::from(strength)
            );
            assert_eq!(changed.stats.values["ability.dex"].value, 19.0);
            input.choices.remove(&choice.id);
            let cleared = evaluate(&catalog, &input);
            assert_eq!(cleared.stats.values["ability.dex"].value, 18.0);
            assert!(!cleared.retained_choices.contains_key(&choice.id));
        }
    }
    let mut epic = feat;
    epic["abilityIncreaseCap"] = json!(30);
    let (catalog, mut input) = feat_ability_fixture("2024", epic, 20);
    let choice = evaluate(&catalog, &input)
        .choices
        .into_iter()
        .find(|row| row.id.ends_with("/ability-increase-1"))
        .unwrap();
    input.choices.insert(choice.id, vec!["str".into()]);
    assert_eq!(
        evaluate(&catalog, &input).stats.values["ability.str"].value,
        21.0
    );
}

#[test]
fn declared_feat_ability_cap_rejects_fixed_increases_and_supports_higher_printed_caps() {
    let increase = json!({"stat": "ability.str", "operation": "add", "value": 1});
    for (cap, start, allowed) in [
        (Some(20), 19, true),
        (Some(20), 20, false),
        (Some(20), 21, false),
        (Some(30), 20, true),
        (Some(30), 29, true),
        (Some(30), 30, false),
        (None, 20, true),
    ] {
        let mut feat = json!({"modifiers": [increase.clone()]});
        if let Some(cap) = cap {
            feat["abilityIncreaseCap"] = json!(cap);
        }
        let (catalog, input) = feat_ability_fixture("2024", feat, start);
        let slot = input.choices.keys().next().unwrap();
        let result = evaluate(&catalog, &input);
        assert_eq!(result.retained_choices.contains_key(slot), allowed);
        assert_eq!(
            result.stats.values["ability.str"].value,
            f64::from(if allowed { start + 1 } else { start })
        );
        assert_eq!(
            result
                .issues
                .iter()
                .any(|issue| issue.path == *slot && issue.code == "ability_increase_cap"),
            !allowed
        );
    }
    let (catalog, input) = feat_ability_fixture(
        "2014",
        json!({
            "abilityIncreaseCap": 20,
            "modifiers": [increase.clone()],
            "grants": [{"kind": "modifier", "modifier": increase}]
        }),
        19,
    );
    let result = evaluate(&catalog, &input);
    assert!(result.retained_choices.is_empty());
    assert_eq!(result.stats.values["ability.str"].value, 19.0);
}

#[test]
fn declared_feat_ability_cap_preserves_transcribed_acquisitions() {
    let feat = json!({
        "abilityIncreaseCap": 20,
        "modifiers": [{"stat": "ability.str", "operation": "add", "value": 1}],
        "abilityOptions": [{"abilities": ["dex", "con"], "choose": 1, "increase": 1}]
    });
    let (catalog, mut input) = feat_ability_fixture("2014", feat, 19);
    let choice = evaluate(&catalog, &input)
        .choices
        .into_iter()
        .find(|row| row.id.ends_with("/ability-increase-1"))
        .unwrap();
    input.choices.insert(choice.id.clone(), vec!["dex".into()]);
    input.abilities = None;
    input.transcribed_scores = ["str", "dex", "con", "int", "wis", "cha"]
        .into_iter()
        .zip([21, 21, 18, 18, 18, 18])
        .map(|(name, score)| (name.to_owned(), score))
        .collect();
    let history = evaluate_advancement(&catalog, &input, 2);
    assert_eq!(history.retained_choices, input.choices);
    assert_eq!(history.stats.values["ability.str"].value, 21.0);
    assert_eq!(history.stats.values["ability.dex"].value, 21.0);
}

#[test]
fn linked_feat_prints_share_acquisition_without_sharing_prerequisites_or_benefits() {
    let class = entry(
        "class.demo.guard",
        "demo.core",
        json!({"hitDie": "d10", "levels": [
            {"level": 1},
            {"level": 2, "featChoices": [{"id": "training", "anyEligible": true}]},
            {"level": 3, "featChoices": [{"id": "training", "anyEligible": true}]}
        ]}),
    );
    let mut earlier = entry("feat.demo.keeper", "demo.core", json!({}));
    let later = entry(
        "feat.reprint.guardian",
        "demo.reprint",
        json!({"prerequisites": [{"kind": "level", "minimum": 3}]}),
    );
    earlier.dependencies.insert(
        later.reference.pack_id.clone(),
        later.reference.pack_version.clone(),
    );
    earlier.relations.push(Relation {
        kind: "equivalentTo".into(),
        target: later.reference.entry_id.clone(),
    });
    let mut unrelated = entry("feat.local.keeper", "demo.homebrew", json!({}));
    unrelated.homebrew = true;
    unrelated.dependencies.insert(
        later.reference.pack_id.clone(),
        later.reference.pack_version.clone(),
    );
    unrelated.relations.push(Relation {
        kind: "variantOf".into(),
        target: later.reference.entry_id.clone(),
    });
    let asi = entry(
        "feat.demo.increase",
        "demo.core",
        json!({"repeatable": true}),
    );
    let catalog = [
        class.clone(),
        earlier.clone(),
        later.clone(),
        unrelated.clone(),
        asi.clone(),
    ];
    let mut build = BuilderInput {
        classes: vec![class.reference.clone(); 3],
        ..BuilderInput::default()
    };
    let starting = evaluate(&catalog, &build);
    let slot = |level| {
        starting
            .choices
            .iter()
            .find(|row| row.level == level && row.label == "Talento")
            .unwrap()
            .id
            .clone()
    };
    let first = slot(2);
    let second = slot(3);
    assert!(
        !starting
            .choices
            .iter()
            .find(|row| row.id == first)
            .unwrap()
            .options
            .iter()
            .find(|option| option.entry.as_ref() == Some(&later.reference))
            .unwrap()
            .available
    );
    build.choices = BTreeMap::from([
        (first, vec![earlier.reference.key()]),
        (second.clone(), vec![later.reference.key()]),
    ]);
    // The usual prerequisite exception never waives the acquisition limit.
    build.prerequisite_waivers.insert(later.reference.clone());
    let result = evaluate(&catalog, &build);
    let choices = &result
        .choices
        .iter()
        .find(|row| row.id == second)
        .unwrap()
        .options;
    let candidate = |reference: &EntryRef| {
        choices
            .iter()
            .find(|option| option.entry.as_ref() == Some(reference))
            .unwrap()
    };
    assert!(!candidate(&later.reference).available);
    assert!(candidate(&unrelated.reference).available);
    assert!(candidate(&asi.reference).available);
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.path == second && issue.code == "already_acquired")
    );
    assert!(result.grants.iter().any(
        |row| matches!(&row.benefit, Benefit::Entry { entry, .. } if entry == &earlier.reference)
    ));
    assert!(!result.grants.iter().any(
        |row| matches!(&row.benefit, Benefit::Entry { entry, .. } if entry == &later.reference)
    ));

    // An edition outside the declaring release's dependency is not treated as an alias.
    let mut unlinked = catalog.clone();
    unlinked[1]
        .dependencies
        .insert(later.reference.pack_id.clone(), "2.0.0".into());
    assert_eq!(evaluate(&unlinked, &build).retained_choices, build.choices);

    build
        .choices
        .insert(second, vec![unrelated.reference.key()]);
    assert_eq!(evaluate(&catalog, &build).retained_choices, build.choices);
}

#[test]
fn a_reprint_blocks_new_acquisition_after_multiclassing_but_preserves_recorded_choices() {
    let primary = entry(
        "class.demo.guard",
        "demo.core",
        json!({"hitDie": "d10", "levels": [
            {"level": 1}, {"level": 2, "featChoices": [{"id": "training", "anyEligible": true}]}
        ]}),
    );
    let secondary = entry(
        "class.demo.watcher",
        "demo.core",
        json!({"hitDie": "d8", "levels": [
            {"level": 1}, {"level": 2, "featChoices": [{"id": "training", "anyEligible": true}]}
        ]}),
    );
    let mut older = entry("feat.demo.guardian", "demo.core", json!({}));
    let newer = entry("feat.reprint.keeper", "demo.reprint", json!({}));
    let mut corrected = older.clone();
    corrected.reference.pack_version = "2.0.0".into();
    corrected.reference.revision = 2;
    corrected.dependencies.insert(
        newer.reference.pack_id.clone(),
        newer.reference.pack_version.clone(),
    );
    corrected.relations.push(Relation {
        kind: "revisionOf".into(),
        target: newer.reference.entry_id.clone(),
    });

    let repeatable = entry(
        "feat.demo.increase",
        "demo.core",
        json!({"repeatable": true}),
    );
    let mut build = BuilderInput {
        classes: vec![
            primary.reference.clone(),
            primary.reference.clone(),
            secondary.reference.clone(),
            secondary.reference.clone(),
        ],
        ..BuilderInput::default()
    };
    let initial = evaluate(
        &[
            primary.clone(),
            secondary.clone(),
            older.clone(),
            newer.clone(),
        ],
        &build,
    );
    let group = |level| {
        initial
            .choices
            .iter()
            .find(|row| row.level == level && row.label == "Talento")
            .unwrap()
            .id
            .clone()
    };
    let original = group(2);
    let advancement = group(4);
    build
        .choices
        .insert(original.clone(), vec![older.reference.key()]);
    build.historical_references.insert(older.reference.clone());
    older.selectable = false;
    let catalog = [
        primary,
        secondary,
        older.clone(),
        corrected,
        newer.clone(),
        repeatable.clone(),
    ];
    let after = evaluate_advancement(&catalog, &build, 3);
    assert_eq!(after.retained_choices, build.choices);
    let options = &after
        .choices
        .iter()
        .find(|row| row.id == advancement)
        .unwrap()
        .options;
    assert!(
        options
            .iter()
            .any(|option| option.entry.as_ref() == Some(&newer.reference) && !option.available)
    );
    assert!(
        options
            .iter()
            .any(|option| option.entry.as_ref() == Some(&repeatable.reference) && option.available)
    );

    build
        .choices
        .insert(advancement.clone(), vec![newer.reference.key()]);
    build.historical_references.insert(newer.reference.clone());
    assert!(
        !evaluate_advancement(&catalog, &build, 3)
            .retained_choices
            .contains_key(&advancement)
    );
    let recorded = evaluate_advancement(&catalog, &build, 4);
    assert_eq!(recorded.retained_choices, build.choices);
    for reference in [&older.reference, &newer.reference] {
        assert!(
            recorded.grants.iter().any(
                |row| matches!(&row.benefit, Benefit::Entry { entry, .. } if entry == reference)
            )
        );
    }
}

#[test]
fn preparation_formula_uses_casting_ability_and_personal_class_slots() {
    use grimoria_compendium::builder::preparation_options_with_modifier;
    let class = entry(
        "class.demo.keeper",
        "demo.core",
        json!({
        "hitDie":8,"levels":[{"level":1},{"level":2},{"level":3}],
        "spellcasting":{"ability":"wis","list":{"class":{"target":"class.demo.keeper"}},
            "slots":[{"level":1,"progression":{"target":"progression.demo.slots"}}],
            "preparedFormula":{"version":1,"classLevels":"halfDown","minimum":1}}}),
    );
    let catalog: Vec<_> = [class.clone(), track("progression.demo.slots", &[0, 2, 3])]
        .into_iter()
        .chain((0..8).map(|i| spell(&format!("spell.demo.choice-{i}"), 1, &class)))
        .collect();
    let options = |level, modifier| {
        preparation_options_with_modifier(&catalog, &class.reference, level, None, modifier)
    };
    assert!(options(1, Some(3)).is_none());
    assert!(options(2, None).is_none());
    assert_eq!(options(2, Some(-2)).unwrap().capacity, 1);
    assert_eq!(options(3, Some(3)).unwrap().capacity, 4);
    let build = BuilderInput {
        classes: vec![class.reference.clone(); 3],
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::PhysicalRolls,
            scores: BTreeMap::from([
                ("str".into(), 10),
                ("dex".into(), 10),
                ("con".into(), 10),
                ("int".into(), 10),
                ("wis".into(), 16),
                ("cha".into(), 10),
            ]),
        }),
        ..BuilderInput::default()
    };
    let result = evaluate(&catalog, &build);
    let groups: Vec<_> = result
        .choices
        .iter()
        .filter(|c| c.spell_purpose == Some(grimoria_compendium::builder::SpellPurpose::Prepared))
        .collect();
    assert_eq!(groups.len(), 1);
    assert_eq!((groups[0].level, groups[0].min), (2, 4));
}

#[test]
fn unavailable_feat_grants_are_diagnosed_before_taking_the_feat() {
    let class = entry(
        "class.demo.channeler",
        "demo.core",
        json!({"hitDie":"d8","levels":[{"level":2,"featChoices":[
            {"id":"training","anyEligible":true}
        ]}]}),
    );
    let mut previous_spell = entry("spell.demo.older-healing", "demo.core", json!({"level":1}));
    previous_spell.selectable = false;
    let current_spell = entry(
        "spell.demo.current-healing",
        "demo.core",
        json!({"level":1}),
    );
    let legacy_feat = entry(
        "feat.demo.previous-gift",
        "demo.core",
        json!({"grants":[{"kind":"entry","entry":{"target":previous_spell.reference.entry_id}}]}),
    );
    let blocked_choice = entry(
        "feat.demo.unavailable-spell-choice",
        "demo.core",
        json!({"choices":[{"id":"healing","min":1,"max":1,"options":[
            {"id":"older","entry":{"target":previous_spell.reference.entry_id}}
        ]}],"spellGrants":[
            {"version":1,"targetChoice":"healing","minLevel":1,"edition":"2014",
             "ability":"wis","castWithSlots":true,"freeComponents":"normal","freeConcentration":"normal"}
        ]}),
    );
    let mut optional_choice = entry(
        "feat.demo.optional-spell-choice",
        "demo.core",
        blocked_choice.data.clone(),
    );
    optional_choice.data["choices"][0]["min"] = json!(0);
    let usable = entry(
        "feat.demo.current-gift",
        "demo.core",
        json!({"choices":[{"id":"healing","min":1,"max":1,"options":[
            {"id":"older","entry":{"target":previous_spell.reference.entry_id}},
            {"id":"current","entry":{"target":current_spell.reference.entry_id}}
        ]}],"spellGrants":[
            {"version":1,"targetChoice":"healing","minLevel":1,"edition":"2024",
             "ability":"wis","castWithSlots":true,"freeComponents":"normal","freeConcentration":"normal"}
        ]}),
    );
    let mut build = BuilderInput {
        classes: vec![class.reference.clone(); 2],
        ..Default::default()
    };
    let catalog = [
        class.clone(),
        previous_spell.clone(),
        current_spell.clone(),
        legacy_feat.clone(),
        blocked_choice.clone(),
        optional_choice.clone(),
        usable.clone(),
    ];
    let initial = evaluate(&catalog, &build);
    let picker = |report: &grimoria_compendium::builder::BuilderResult| {
        report
            .choices
            .iter()
            .find(|row| row.id.ends_with("/feat-training"))
            .unwrap()
            .clone()
    };
    let available = picker(&initial);
    assert!(available.options.iter().any(|option| {
        option.entry.as_ref() == Some(&optional_choice.reference) && option.available
    }));
    for unavailable in [&legacy_feat, &blocked_choice] {
        assert!(available.options.iter().any(|option| {
            option.entry.as_ref() == Some(&unavailable.reference)
                && !option.available
                && option
                    .issues
                    .iter()
                    .any(|issue| issue.code == "feat_grant_unavailable")
        }));
        build
            .choices
            .insert(available.id.clone(), vec![unavailable.reference.key()]);
        let rejected = evaluate(&catalog, &build);
        assert!(!rejected.retained_choices.contains_key(&available.id));
        assert!(
            !rejected
                .grants
                .iter()
                .any(|grant| grant.source == unavailable.reference)
        );
    }
    build
        .choices
        .insert(available.id.clone(), vec![usable.reference.key()]);
    let qualified = evaluate(&catalog, &build);
    assert_eq!(
        qualified.retained_choices[&available.id],
        [usable.reference.key()]
    );
    let group = qualified
        .choices
        .iter()
        .find(|group| group.id.ends_with("/healing"))
        .unwrap();
    assert_eq!(
        group
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect::<Vec<_>>(),
        ["current"]
    );
    build
        .choices
        .insert(group.id.clone(), vec!["current".into()]);
    assert!(
        evaluate(&catalog, &build)
            .references
            .contains(&current_spell.reference)
    );

    // The pinned release of a previously selected feat still owns its acquired spell.
    build.choices.remove(&group.id);
    build
        .choices
        .insert(available.id.clone(), vec![legacy_feat.reference.key()]);
    build.historical_references.extend([
        legacy_feat.reference.clone(),
        previous_spell.reference.clone(),
    ]);
    let replayed = evaluate_advancement(&catalog, &build, 2);
    assert_eq!(
        replayed.retained_choices[&available.id],
        [legacy_feat.reference.key()]
    );
    assert!(
        replayed
            .granted_spells
            .iter()
            .any(|grant| grant.source == legacy_feat.reference
                && grant.entry == previous_spell.reference)
    );
}

#[test]
fn casting_feature_prerequisites_require_the_acquired_class_capability() {
    let choices = json!([{"id":"training","anyEligible":true}]);
    let levels = json!([
        {"level":1,"featChoices":choices}, {"level":2,"featChoices":choices},
        {"level":3,"featChoices":choices,"subclasses":[{"target":"subclass.demo.spellsword"}]},
        {"level":4,"featChoices":choices}
    ]);
    let martial = entry(
        "class.demo.martial",
        "demo.core",
        json!({"hitDie":"d8","levels":levels}),
    );
    let slots = json!([{"level":1,"progression":{"target":"progression.demo.spell-slots"}}]);
    let paladin = entry(
        "class.demo.paladin",
        "demo.core",
        json!({"hitDie":"d8","levels":levels,
        "spellcasting":{"slots":slots}}),
    );
    let subclass = entry(
        "subclass.demo.spellsword",
        "demo.core",
        json!({
        "parent":{"target":martial.reference.entry_id},"levels":[{"level":3}],
        "spellcasting":{"slots":slots}}),
    );
    let warlock = entry(
        "class.demo.warlock",
        "demo.core",
        json!({"hitDie":"d8","levels":levels,
        "spellcasting":{"pact":{"count":{"target":"progression.demo.pact-count"},
          "level":{"target":"progression.demo.pact-rank"}}}}),
    );
    let spellcasting = json!({"kind":"castingFeature","feature":"spellcasting"});
    let pact_magic = json!({"kind":"castingFeature","feature":"pactMagic"});
    let book = entry(
        "feat.demo.arcane-cards",
        "demo.core",
        json!({"prerequisites":[spellcasting]}),
    );
    let adept = entry(
        "feat.demo.battle-mage",
        "demo.core",
        json!({"prerequisites":[
            {"kind":"all","conditions":[{"kind":"level","minimum":4},{"kind":"any","conditions":[spellcasting,pact_magic]}]}
        ]}),
    );
    let spell = entry("spell.demo.glow", "demo.core", json!({"level":0}));
    let species = entry(
        "species.demo.faerie",
        "demo.core",
        json!({"grants":[{"kind":"entry","entry":{"target":spell.reference.entry_id}}]}),
    );
    let item = entry(
        "magic-item.demo.lantern",
        "demo.core",
        json!({"itemCasting":[
            {"version":1,"target":spell.reference.entry_id,"ability":"cha","minLevel":1,"edition":"2024",
            "castWithSlots":false,"freeComponents":"normal","freeConcentration":"normal"}
        ]}),
    );
    let catalog: Vec<_> = [
        martial.clone(),
        paladin.clone(),
        subclass.clone(),
        warlock.clone(),
        book.clone(),
        adept.clone(),
        spell.clone(),
        species.clone(),
        item.clone(),
    ]
    .into_iter()
    .chain(casting_track("spell-slots", &[0, 2, 2, 3]))
    .chain(casting_track("pact-count", &[1, 2, 2, 2]))
    .chain(casting_track("pact-rank", &[1, 1, 2, 2]))
    .collect();
    for (class, level, wants_spellcasting, wants_war_caster) in [
        (&martial, 4, false, false),
        (&paladin, 1, false, false),
        (&paladin, 2, true, false),
        (&paladin, 4, true, true),
        (&warlock, 4, false, true),
    ] {
        let input = BuilderInput {
            classes: vec![class.reference.clone(); level],
            species: Some(species.reference.clone()),
            equipped: vec![item.reference.clone()],
            ..Default::default()
        };
        let report = evaluate(&catalog, &input);
        assert!(
            report
                .granted_spells
                .iter()
                .any(|grant| grant.source == species.reference && grant.entry == spell.reference)
        );
        let group = report
            .choices
            .iter()
            .find(|row| row.level == level as u8 && row.id.ends_with("/feat-training"))
            .unwrap();
        for (feat, available) in [(&book, wants_spellcasting), (&adept, wants_war_caster)] {
            let option = group
                .options
                .iter()
                .find(|option| option.entry.as_ref() == Some(&feat.reference))
                .unwrap();
            assert_eq!(
                option.available, available,
                "{} at level {level} for {}",
                class.name, feat.name
            );
            if !available {
                assert!(
                    option
                        .issues
                        .iter()
                        .all(|issue| issue.code == "prerequisite")
                );
            }
            let mut selected = input.clone();
            selected
                .choices
                .insert(group.id.clone(), vec![option.id.clone()]);
            let updated = evaluate(&catalog, &selected);
            assert_eq!(updated.retained_choices.contains_key(&group.id), available);
        }
    }

    let mut martial_build = BuilderInput {
        classes: vec![martial.reference.clone(); 4],
        ..Default::default()
    };
    let preview = evaluate(&catalog, &martial_build);
    let lineage = preview
        .choices
        .iter()
        .find(|row| {
            row.options
                .iter()
                .any(|option| option.entry.as_ref() == Some(&subclass.reference))
        })
        .unwrap();
    let spellsword = lineage
        .options
        .iter()
        .find(|option| option.entry.as_ref() == Some(&subclass.reference))
        .unwrap();
    martial_build
        .choices
        .insert(lineage.id.clone(), vec![spellsword.id.clone()]);
    let preview = evaluate(&catalog, &martial_build);
    assert!(
        preview
            .choices
            .iter()
            .filter(|row| row.level == 4 && row.id.ends_with("/feat-training"))
            .flat_map(|group| &group.options)
            .any(|option| option.available && option.entry.as_ref() == Some(&adept.reference))
    );
}
