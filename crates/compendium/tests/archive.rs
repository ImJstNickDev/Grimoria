use std::io::{Cursor, Write};

use grimoria_compendium::archive::{
    MAX_ARCHIVE_BYTES, decode_archive, is_asset_path, verify_assets,
};
use image::{DynamicImage, ImageFormat};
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

fn synthetic_pack() -> Value {
    serde_json::from_str(include_str!(
        "../../../contracts/compendium/fixtures/multisource.json"
    ))
    .unwrap()
}

fn package(assets: Value, files: Vec<(&str, &[u8])>) -> Vec<u8> {
    let mut pack = synthetic_pack();
    pack["manifest"]["assets"] = assets;
    zip_pack(&pack, files)
}

fn package_with_illustration(path: &str, content: &[u8]) -> Vec<u8> {
    let mut pack = synthetic_pack();
    pack["manifest"]["assets"] = assets_for(path, content);
    pack["entries"][0]["illustrations"] = json!([{
        "path": path,
        "alt": {"en": "Small synthetic illustration"}
    }]);
    zip_pack(&pack, vec![(path, content)])
}

#[test]
fn species_thumbnails_are_manifest_bound_static_webp() {
    let path = "assets/portrait.webp";
    let mut image = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(320, 320)
        .write_to(&mut image, ImageFormat::WebP)
        .unwrap();
    let bytes = image.into_inner();
    let mut pack = synthetic_pack();
    let entry = &mut pack["entries"][0];
    entry["id"] = json!(format!(
        "species.{}.portrait",
        entry["source"].as_str().unwrap()
    ));
    entry["kind"] = json!("species");
    entry["data"] = json!({});
    entry["relations"] = json!([]);
    entry["thumbnail"] = json!(path);
    pack["entries"].as_array_mut().unwrap().truncate(1);
    pack["manifest"]["assets"] = assets_for(path, &bytes);
    decode_archive(&zip_pack(&pack, vec![(path, &bytes)])).unwrap();

    pack["entries"][0]["thumbnailSource"] = json!("rule.test.source");
    assert_diagnostic(
        &zip_pack(&pack, vec![(path, &bytes)]),
        "/entries/0/thumbnailSource",
        "invalid_thumbnail_source",
    );
    pack["entries"][0]
        .as_object_mut()
        .unwrap()
        .remove("thumbnailSource");

    pack["entries"][0]["thumbnail"] = json!("assets/missing.webp");
    assert_diagnostic(
        &zip_pack(&pack, vec![(path, &bytes)]),
        "/entries/0/thumbnail",
        "unknown_asset",
    );
    pack["entries"][0]["thumbnail"] = json!(path);
    pack["manifest"]["assets"] = assets_for(path, b"not an image");
    assert_diagnostic(
        &zip_pack(&pack, vec![(path, b"not an image")]),
        path,
        "invalid_thumbnail",
    );

    let mut small = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(80, 80)
        .write_to(&mut small, ImageFormat::WebP)
        .unwrap();
    let small = small.into_inner();
    pack["manifest"]["assets"] = assets_for(path, &small);
    assert_diagnostic(
        &zip_pack(&pack, vec![(path, &small)]),
        path,
        "invalid_thumbnail",
    );
}

fn zip_pack(pack: &Value, files: Vec<(&str, &[u8])>) -> Vec<u8> {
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

fn image_bytes(format: ImageFormat, width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut bytes, format)
        .unwrap();
    bytes.into_inner()
}

#[test]
fn accepts_static_illustrations_in_each_supported_format() {
    for (path, format) in [
        ("assets/sample.png", ImageFormat::Png),
        ("assets/sample.jpeg", ImageFormat::Jpeg),
        ("assets/sample.webp", ImageFormat::WebP),
    ] {
        let bytes = image_bytes(format, 2, 2);
        let decoded = decode_archive(&package_with_illustration(path, &bytes)).unwrap();
        assert_eq!(decoded.assets[path], bytes);
    }
}

#[test]
fn rejects_illustrations_with_mismatched_or_invalid_bytes() {
    let png = image_bytes(ImageFormat::Png, 2, 2);
    let path = "assets/sample.jpeg";
    assert_diagnostic(
        &package_with_illustration(path, &png),
        path,
        "invalid_illustration",
    );

    let path = "assets/sample.png";
    assert_diagnostic(
        &package_with_illustration(path, &png[..12]),
        path,
        "invalid_illustration",
    );
}

#[test]
fn rejects_oversized_and_animated_illustrations() {
    let path = "assets/sample.png";
    let png = image_bytes(ImageFormat::Png, 4097, 1);
    assert_diagnostic(
        &package_with_illustration(path, &png),
        path,
        "invalid_illustration",
    );

    // Two 1x1 synthetic WebP frames, black then white.
    let webp = hex::decode(concat!(
        "524946468400000057454250565038580a00000002000000000000000000414e494d06000000",
        "ffffffff0000414e4d4626000000000000000000000000000000640000025650384c0e000000",
        "2f00000000071011fd0f4444ff03414e4d462a00000000000000000000000000000064000000",
        "5650384c110000002f0000000007d0fffef7bfff8188e87f0000"
    ))
    .unwrap();
    // Two 2x2 synthetic APNG frames.
    let apng = hex::decode(concat!(
        "89504e470d0a1a0a0000000d4948445200000002000000020802000000fdd49a7300000009",
        "704859730000000100000001004f25c4d6000000086163544c0000000200000000f38d9370",
        "0000001a6663544c0000000000000002000000020000000000000000000100010000e40133",
        "e10000001549444154789c63646060f8cfc0c002c48cffff0300132804034252002b000000",
        "1a6663544c0000000100000002000000010000000000000001000100010000c878b8f80000",
        "00136664415400000002789c63fcff9f8191f13f000c070301992b85a90000000049454e44",
        "ae426082"
    ))
    .unwrap();
    for (path, image) in [("assets/sample.webp", webp), ("assets/sample.png", apng)] {
        let errors = decode_archive(&package_with_illustration(path, &image)).unwrap_err();
        assert_eq!(errors[0].path, path);
        assert_eq!(errors[0].code, "invalid_illustration");
        assert_eq!(errors[0].message, "Illustration must be a static image");
    }
}

#[test]
fn json_and_zip_keep_exact_prices_and_legacy_numeric_spelling() {
    let mut pack = synthetic_pack();
    let make = |kind, id, data| {
        json!({
            "kind":kind,"id":id,"source":"glass2024","revision":1,"visibility":"public",
            "translations":{"en":{"name":"A synthetic fixture","description":"Example."}},
            "data":data,"relations":[]
        })
    };
    let row = |amount, label| {
        make(
            "item",
            label,
            json!({
                "weightLb":101,
                "cost":{"amount":amount,"currency":{"target":"currency.glass2024.gold"}}
            }),
        )
    };
    pack["entries"].as_array_mut().unwrap().extend([
        make(
            "currency",
            "currency.glass2024.gold",
            json!({"symbol":"gp"}),
        ),
        row(102, "item.glass2024.large"),
        row(103, "item.glass2024.maximum"),
        row(104, "item.glass2024.too-expensive"),
        row(105, "item.glass2024.ordinary"),
    ]);
    let raw = |value: &Value| {
        value
            .to_string()
            .replace("\"weightLb\":101", "\"weightLb\":1.00e+3")
            .replace("\"amount\":102", "\"amount\":80000000000000.01")
            .replace("\"amount\":103", "\"amount\":90071992547409.91")
            .replace("\"amount\":104", "\"amount\":90071992547409.92")
            .replace("\"amount\":105", "\"amount\":0.200")
    };
    let plain =
        grimoria_compendium::parse_pack(&serde_json::from_str(&raw(&pack)).unwrap()).unwrap();
    let archived = decode_archive(&zip(
        &[
            (MANIFEST, pack["manifest"].to_string().as_bytes()),
            (ENTRIES, raw(&pack["entries"]).as_bytes()),
        ],
        CompressionMethod::Stored,
    ))
    .unwrap();
    assert_eq!(json!(plain), json!(archived.pack));
    let prices: Vec<_> = plain.entries[3..]
        .iter()
        .map(|entry| entry.data["cost"]["amount"].to_string())
        .collect();
    assert_eq!(
        prices,
        [
            "80000000000000.01",
            "90071992547409.91",
            "90071992547409.92",
            "0.2"
        ]
    );
    assert_eq!(plain.entries[3].data["weightLb"].to_string(), "1000.0");
    let digits_outside_storage = raw(&pack).replace("80000000000000.01", "1e-16384");
    let errors =
        grimoria_compendium::parse_pack(&serde_json::from_str(&digits_outside_storage).unwrap())
            .unwrap_err();
    assert_eq!(errors[0].path, "/entries/3/data");
}
