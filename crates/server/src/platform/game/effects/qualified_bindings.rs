use std::{collections::BTreeMap, sync::LazyLock};

use super::{Deserialize, EntryRef, QualifiedRule};

#[derive(Deserialize)]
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
struct Registry {
    schema_version: u32,
    bindings: Vec<Binding>,
}

static REGISTRY: LazyLock<BTreeMap<EntryRef, QualifiedRule>> = LazyLock::new(|| {
    let registry: Registry = serde_json::from_str(include_str!(
        "../../../../../../contracts/rules/qualified-effect-bindings.v1.json"
    ))
    .expect("qualified effect bindings must follow the registered format");
    assert_eq!(registry.schema_version, 1);
    let mut effects = BTreeMap::new();
    for binding in registry.bindings {
        let rule = match binding.effect {
            Adapter::Haste => QualifiedRule::Haste,
        };
        assert!(effects.insert(binding.source, rule).is_none());
    }
    effects
});

pub(super) fn resolve(reference: &EntryRef) -> Option<QualifiedRule> {
    REGISTRY.get(reference).copied()
}
