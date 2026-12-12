use std::{collections::BTreeMap, sync::LazyLock};

use super::{Deserialize, EntryRef, QualifiedRule};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Adapter {
    Haste,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    source: EntryRef,
    effect: Adapter,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContinuityOwner {
    pack_id: String,
    entry_id: String,
    effect: Adapter,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registry {
    schema_version: u32,
    bindings: Vec<Binding>,
    #[serde(default)]
    continuity_owners: Vec<ContinuityOwner>,
}

struct Bindings {
    exact: BTreeMap<EntryRef, QualifiedRule>,
    continuity: BTreeMap<String, BTreeMap<String, QualifiedRule>>,
}

static REGISTRY: LazyLock<Bindings> = LazyLock::new(|| {
    let registry: Registry = serde_json::from_str(include_str!(
        "../../../../../../contracts/rules/qualified-effect-bindings.v1.json"
    ))
    .expect("qualified effect bindings must follow the registered format");
    assert_eq!(registry.schema_version, 1);
    let rule = |adapter| match adapter {
        Adapter::Haste => QualifiedRule::Haste,
    };
    let mut exact = BTreeMap::new();
    for binding in registry.bindings {
        assert!(exact.insert(binding.source, rule(binding.effect)).is_none());
    }
    let mut continuity = BTreeMap::<_, BTreeMap<_, _>>::new();
    for owner in registry.continuity_owners {
        let group = rule(owner.effect);
        assert!(exact.iter().any(|(source, &existing)| {
            source.pack_id == owner.pack_id
                && source.entry_id == owner.entry_id
                && existing == group
        }));
        assert!(
            continuity
                .entry(owner.pack_id)
                .or_default()
                .insert(owner.entry_id, group)
                .is_none()
        );
    }
    Bindings { exact, continuity }
});

pub(super) fn resolve(reference: &EntryRef) -> Option<QualifiedRule> {
    REGISTRY.exact.get(reference).copied()
}

pub(super) fn continuity(reference: &EntryRef) -> Option<QualifiedRule> {
    REGISTRY
        .continuity
        .get(&reference.pack_id)?
        .get(&reference.entry_id)
        .copied()
}
