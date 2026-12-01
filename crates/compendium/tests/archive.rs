use std::io::{Cursor, Write};

use grimoria_compendium::archive::{
    MAX_ARCHIVE_BYTES, decode_archive, is_asset_path, verify_assets,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const MANIFEST: &str = "manifest.json";
const ENTRIES: &str = "entries.json";
const ASSET: &str = "assets/sample.txt";
const CONTENT: &[u8] = b"Synthetic fixture";

fn assets_for(path: &str, content: &[u8]) -> Value {
    json!([{"path": path, "sha256": hex::encode(Sha256::digest(content))}])
}

fn zip(members: &[(&str, &[u8])], compression: CompressionMethod) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(compression);
    for &(path, contents) in members {
        zip.start_file(path, options).unwrap();
        zip.write_all(contents).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn package(assets: Value, files: Vec<(&str, &[u8])>) -> Vec<u8> {
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../contracts/compendium/fixtures/multisource.json"
    ))
    .unwrap();
    pack["manifest"]["assets"] = assets;
    let manifest = serde_json::to_vec(&pack["manifest"]).unwrap();
    let entries = serde_json::to_vec(&pack["entries"]).unwrap();
    let mut members = vec![
        (MANIFEST, manifest.as_slice()),
        (ENTRIES, entries.as_slice()),
    ];
    members.extend(files);
    zip(&members, CompressionMethod::Deflated)
}

fn assert_diagnostic(bytes: &[u8], path: &str, code: &str) {
    let errors = decode_archive(bytes).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == path && error.code == code),
        "{errors:?}"
    );
}

#[test]
fn reads_a_pack_and_verifies_declared_asset_bytes() {
    let decoded =
        decode_archive(&package(assets_for(ASSET, CONTENT), vec![(ASSET, CONTENT)])).unwrap();
    assert_eq!(decoded.pack.manifest.id, "demo.almanac");
    assert_eq!(decoded.pack.entries.len(), 2);
    assert_eq!(decoded.assets[ASSET], CONTENT);
    verify_assets(&decoded.pack.manifest, &decoded.assets).unwrap();
    let error = verify_assets(&decoded.pack.manifest, &Default::default()).unwrap_err();
    assert_eq!(
        (error.path.as_str(), error.code.as_str()),
        (ASSET, "missing_asset")
    );
}

#[test]
fn rejects_missing_and_unlisted_members() {
    let bytes = zip(&[(MANIFEST, b"{}")], CompressionMethod::Stored);
    assert_diagnostic(&bytes, ENTRIES, "missing_member");

    let bytes = package(assets_for(ASSET, CONTENT), vec![]);
    assert_diagnostic(&bytes, ASSET, "missing_asset");

    let bytes = package(json!([]), vec![(ASSET, CONTENT)]);
    assert_diagnostic(&bytes, ASSET, "undeclared_asset");

    let bytes = package(json!([]), vec![("notes.txt", CONTENT)]);
    assert_diagnostic(&bytes, "notes.txt", "unexpected_member");
}

#[test]
fn rejects_a_repeated_manifest() {
    let other = "manifest.copy";
    let mut bytes = zip(
        &[(MANIFEST, b"{}"), (other, b"{}")],
        CompressionMethod::Stored,
    );

    // Rename the second synthetic file in both ZIP headers. The writer
    // refuses duplicates, but the importer still has to check for them.
    let mut occurrences = 0;
    for offset in 0..=bytes.len() - other.len() {
        let name = &mut bytes[offset..offset + other.len()];
        if name == other.as_bytes() {
            name.copy_from_slice(MANIFEST.as_bytes());
            occurrences += 1;
        }
    }
    assert_eq!(occurrences, 2);
    assert_diagnostic(&bytes, "archive", "duplicate_member");
}

#[test]
fn rejects_malformed_json_and_incorrect_asset_hashes() {
    let bytes = zip(
        &[(MANIFEST, b"{"), (ENTRIES, b"[]")],
        CompressionMethod::Stored,
    );
    assert_diagnostic(&bytes, MANIFEST, "invalid_json");

    let bytes = package(
        assets_for(ASSET, b"other synthetic content"),
        vec![(ASSET, CONTENT)],
    );
    assert_diagnostic(&bytes, ASSET, "hash_mismatch");

    let asset = json!({"path": ASSET, "sha256": hex::encode(Sha256::digest(CONTENT))});
    let bytes = package(json!([asset.clone(), asset]), vec![(ASSET, CONTENT)]);
    assert_diagnostic(&bytes, "/manifest/assets/1/path", "duplicate_asset");
}

#[test]
fn rejects_noncanonical_asset_paths() {
    let path = "assets/./sample.txt";
    let bytes = package(assets_for(path, CONTENT), vec![(path, CONTENT)]);
    assert_diagnostic(&bytes, path, "unexpected_member");

    let boundary = format!("assets/{}x", "è".repeat(508));
    assert_eq!(boundary.len(), 1024);
    assert!(is_asset_path(&boundary));

    let oversized = format!("{boundary}x");
    assert_eq!(oversized.len(), 1025);
    assert!(!is_asset_path(&oversized));
    let bytes = package(assets_for(&oversized, CONTENT), vec![(&oversized, CONTENT)]);
    assert_diagnostic(&bytes, &oversized, "unexpected_member");
}

#[test]
fn bounds_compressed_size_and_member_count() {
    assert_diagnostic(
        &vec![0; MAX_ARCHIVE_BYTES + 1],
        "archive",
        "archive_too_large",
    );

    let paths: Vec<_> = (0..1025)
        .map(|index| format!("assets/{index}.txt"))
        .collect();
    let files: Vec<_> = paths.iter().map(|path| (path.as_str(), &[][..])).collect();
    let bytes = zip(&files, CompressionMethod::Stored);
    assert_diagnostic(&bytes, "archive", "too_many_members");
}

#[test]
fn bounds_decoded_member_and_archive_sizes() {
    const MIB: usize = 1024 * 1024;
    let content = vec![b'x'; 32 * MIB + 1];
    let bytes = zip(&[(ASSET, &content)], CompressionMethod::Deflated);
    assert_diagnostic(&bytes, ASSET, "member_too_large");

    let half = &content[..32 * MIB];
    let bytes = zip(
        &[
            ("assets/a.txt", half),
            ("assets/b.txt", half),
            ("assets/c.txt", b"x"),
        ],
        CompressionMethod::Deflated,
    );
    assert_diagnostic(&bytes, "archive", "archive_too_large");
}

#[test]
fn rejects_asset_symlinks() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.add_symlink(ASSET, "other.txt", SimpleFileOptions::default())
        .unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert_diagnostic(&bytes, ASSET, "invalid_member_type");
}
