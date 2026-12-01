use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

struct Workspace(tempfile::TempDir);

impl Workspace {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn put(&self, name: &str, data: &Value) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, serde_json::to_vec(data).unwrap()).unwrap();
        path
    }

    fn read(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.path(name)).unwrap()).unwrap()
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/compendium/fixtures")
        .join(name)
}

fn run(action: &str, paths: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_grimoria-compendium"))
        .arg(action)
        .args(paths)
        .output()
        .expect("the offline conversion CLI must be built")
}

#[test]
fn converts_synthetic_source_and_qualifies_matching_inventory() {
    let work = Workspace::new();
    let pack_path = work.path("pack.json");
    let result = run("convert", &[&fixture("synthetic-import.json"), &pack_path]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let pack = work.read("pack.json");
    assert_eq!(pack["entries"][0]["id"], "rule.moonlit.silver-bell");
    assert_eq!(
        pack["entries"][0]["translations"]["it"]["name"],
        "Campana d’argento"
    );

    let report_path = work.path("report.json");
    let result = run(
        "audit",
        &[
            &fixture("synthetic-inventory.json"),
            &pack_path,
            &report_path,
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let repeated_path = work.path("repeated-report.json");
    let result = run(
        "audit",
        &[
            &fixture("synthetic-inventory.json"),
            &pack_path,
            &repeated_path,
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read(&report_path).unwrap(),
        fs::read(&repeated_path).unwrap()
    );

    let report = work.read("report.json");
    assert_eq!(report["status"], "complete");
    assert_eq!(
        report["categories"],
        json!([{"kind":"rule","expected":1,"converted":1}])
    );
}

#[test]
fn localizes_unmapped_source_field_and_preserves_previous_output() {
    let work = Workspace::new();
    let mut source: Value =
        serde_json::from_slice(&fs::read(fixture("synthetic-import.json")).unwrap()).unwrap();
    source["records"][0]["unmapped"] = json!("anything");
    let source_path = work.put("source.json", &source);
    let pack_path = work.put("pack.json", &json!("previous"));

    let result = run("convert", &[&source_path, &pack_path]);
    assert_eq!(result.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(report["diagnostics"][0]["path"], "/records/0/unmapped");
    assert_eq!(work.read("pack.json"), json!("previous"));
}

#[test]
fn coverage_distinguishes_unavailable_unsupported_manual_and_missing_translations() {
    let work = Workspace::new();
    let report_path = work.path("report.json");
    let inventory_path = work.put(
        "inventory.json",
        &json!({
            "source": "moonlit",
            "available": false,
            "entries": []
        }),
    );
    let result = run("audit", &[&inventory_path, Path::new("-"), &report_path]);
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(work.read("report.json")["status"], "source_unavailable");

    let pack_path = work.path("pack.json");
    let mut source: Value =
        serde_json::from_slice(&fs::read(fixture("synthetic-import.json")).unwrap()).unwrap();
    source["records"][0]["texts"]
        .as_object_mut()
        .unwrap()
        .remove("it");
    let source_path = work.put("source.json", &source);
    assert!(run("convert", &[&source_path, &pack_path]).status.success());
    work.put("inventory.json", &json!({
        "source": "moonlit", "available": true, "entries": [
            {"id":"rule.moonlit.silver-bell", "kind":"rule", "languages":["en","it"]},
            {"id":"rule.moonlit.golden-bell", "kind":"rule", "languages":["en"], "disposition":"unsupported"},
            {"id":"rule.moonlit.bronze-bell", "kind":"rule", "languages":["en"], "disposition":"manual"}
        ]
    }));
    let result = run("audit", &[&inventory_path, &pack_path, &report_path]);
    assert_eq!(result.status.code(), Some(2));
    let report = work.read("report.json");
    assert_eq!(report["status"], "incomplete");
    let entries = report["entries"].as_array().unwrap();
    assert_eq!(entries[0]["statuses"], json!(["manual_review"]));
    assert_eq!(entries[1]["statuses"], json!(["unsupported_entry"]));
    assert_eq!(entries[2]["statuses"], json!(["missing_translation"]));
    assert_eq!(entries[2]["missingLanguages"], json!(["it"]));
}

fn canonical_pack(pack: &str, source: &str, target: Option<&str>, dependencies: Value) -> Value {
    json!({
        "manifest": {
            "schemaVersion": 1, "id": pack, "name": "Fictional book", "version": "1.0.0",
            "sources":[{"id":source,"name":"Fictional book","edition":"2024","family":source}],
            "languages":["en"], "dependencies":dependencies
        },
        "entries":[{
            "id": format!("rule.{source}.bell"), "kind":"rule", "source":source,
            "revision":1, "visibility":"public", "data":{},
            "translations":{"en":{"name":"Bell","description":"An invented rule."}},
            "relations": target.map(|target| vec![json!({"kind":"references","target":target})]).unwrap_or_default()
        }]
    })
}

#[test]
fn rejects_reference_to_transitive_dependency_and_accepts_declared_reference() {
    let work = Workspace::new();
    let distant = canonical_pack("demo.distant", "distant", None, json!([]));
    let nearby = canonical_pack(
        "demo.nearby",
        "nearby",
        Some("rule.distant.bell"),
        json!([{"id":"demo.distant","version":"1.0.0"}]),
    );
    let dependencies = work.put("dependencies.json", &json!([distant, nearby]));

    let release = work.put(
        "release.json",
        &canonical_pack(
            "demo.local",
            "local",
            Some("rule.distant.bell"),
            json!([{"id":"demo.nearby","version":"1.0.0"}]),
        ),
    );
    let result = run("validate", &[&release, &dependencies]);
    assert_eq!(result.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(
        report["diagnostics"][0]["path"],
        "/entries/0/relations/0/target"
    );

    work.put(
        "release.json",
        &canonical_pack(
            "demo.local",
            "local",
            Some("rule.nearby.bell"),
            json!([{"id":"demo.nearby","version":"1.0.0"}]),
        ),
    );
    let result = run("validate", &[&release, &dependencies]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn rejects_cycle_through_another_exact_version_of_same_pack() {
    let work = Workspace::new();
    let release = work.put(
        "release.json",
        &canonical_pack(
            "demo.local",
            "local",
            None,
            json!([{"id":"demo.nearby","version":"1.0.0"}]),
        ),
    );
    let nearby = canonical_pack(
        "demo.nearby",
        "nearby",
        None,
        json!([{"id":"demo.local","version":"0.9.0"}]),
    );
    let mut previous = canonical_pack("demo.local", "local", None, json!([]));
    previous["manifest"]["version"] = json!("0.9.0");
    let dependencies = work.put("dependencies.json", &json!([nearby, previous]));
    let result = run("validate", &[&release, &dependencies]);
    assert_eq!(result.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "dependency_cycle");
}

#[test]
fn refuses_synthetic_domain_data_the_shared_validator_rejects() {
    let work = Workspace::new();
    let mut source: Value =
        serde_json::from_slice(&fs::read(fixture("synthetic-import.json")).unwrap()).unwrap();
    source["records"][0]["category"] = json!("class");
    let source_path = work.put("source.json", &source);
    let pack_path = work.path("pack.json");
    let result = run("convert", &[&source_path, &pack_path]);
    assert_eq!(result.status.code(), Some(1));
    assert!(!pack_path.exists());
    let report: Value = serde_json::from_slice(&result.stderr).unwrap();
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| {
                issue["path"]
                    .as_str()
                    .unwrap()
                    .starts_with("/records/0/attributes")
            })
    );
}

#[test]
fn does_not_qualify_an_inventory_when_pack_references_are_unresolved() {
    let work = Workspace::new();
    let pack_path = work.put(
        "pack.json",
        &canonical_pack("demo.local", "local", Some("rule.missing.bell"), json!([])),
    );
    let inventory_path = work.put(
        "inventory.json",
        &json!({
            "source": "local", "available": true,
            "entries": [{"id":"rule.local.bell", "kind":"rule", "languages":["en"]}]
        }),
    );

    let report_path = work.path("report.json");
    let result = run("audit", &[&inventory_path, &pack_path, &report_path]);
    assert_eq!(result.status.code(), Some(2));
    let report = work.read("report.json");
    assert_eq!(report["status"], "incomplete");
    assert_eq!(
        report["release"],
        json!({"id":"demo.local", "version":"1.0.0"})
    );
    assert_eq!(report["entries"][0]["statuses"], json!(["complete"]));
    assert_eq!(report["diagnostics"][0]["code"], "unresolved_reference");
}
