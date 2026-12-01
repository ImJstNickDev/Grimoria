use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read},
};

use image::{
    ImageDecoder, ImageFormat, Limits,
    codecs::{jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder},
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive};

use crate::{Manifest, Pack, ValidationError, parse_pack};

pub const MAX_ARCHIVE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_UNPACKED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MEMBER_BYTES: u64 = 32 * 1024 * 1024;
const MAX_MEMBERS: usize = 1024;
const MAX_ASSET_PATH_BYTES: usize = 1024;
const MAX_IMAGE_DIMENSION: u32 = 4096;
const MAX_IMAGE_PIXEL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_IMAGE_DECODER_ALLOC: u64 = 96 * 1024 * 1024;
const MANIFEST: &str = "manifest.json";
const ENTRIES: &str = "entries.json";

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

#[derive(Debug)]
pub struct DecodedArchive {
    pub pack: Pack,
    pub assets: BTreeMap<String, Vec<u8>>,
}

/// Reads a canonical ZIP and verifies every declared asset before returning any payload.
pub fn decode_archive(bytes: &[u8]) -> Result<DecodedArchive, Vec<ValidationError>> {
    let (mut archive, mut members) = inspect_archive(bytes).map_err(|error| vec![error])?;
    let manifest = read_json_member(&mut archive, &mut members, MANIFEST)?;
    let entries = read_json_member(&mut archive, &mut members, ENTRIES)?;
    let pack = parse_pack(&Value::Object(Map::from_iter([
        ("manifest".into(), manifest),
        ("entries".into(), entries),
    ])))?;
    let declared: BTreeSet<_> = pack
        .manifest
        .assets
        .iter()
        .map(|asset| asset.path.as_str())
        .collect();

    let mut assets = BTreeMap::new();
    for (path, index) in members {
        if !declared.contains(path.as_str()) {
            return Err(vec![undeclared_asset(&path)]);
        }
        let bytes = read_member(&mut archive, index, &path).map_err(|error| vec![error])?;
        assets.insert(path, bytes);
    }
    verify_assets(&pack.manifest, &assets).map_err(|error| vec![error])?;
    verify_illustrations(&pack, &assets).map_err(|error| vec![error])?;
    Ok(DecodedArchive { pack, assets })
}

pub fn is_asset_path(path: &str) -> bool {
    if path.len() > MAX_ASSET_PATH_BYTES {
        return false;
    }
    path.strip_prefix("assets/").is_some_and(|suffix| {
        suffix.split('/').all(|segment| {
            !matches!(segment, "" | "." | "..")
                && !segment.contains(['\\', ':'])
                && !segment.chars().any(char::is_control)
        })
    })
}

/// Checks that an in-memory asset collection matches the manifest exactly.
pub fn verify_assets(
    manifest: &Manifest,
    assets: &BTreeMap<String, Vec<u8>>,
) -> Result<(), ValidationError> {
    let mut declared = BTreeSet::new();
    for (index, asset) in manifest.assets.iter().enumerate() {
        let path = &asset.path;
        if !is_asset_path(path) {
            return Err(ValidationError::new(
                format!("/manifest/assets/{index}/path"),
                "invalid_asset_path",
                "Expected a safe relative path under assets/ with at most 1024 UTF-8 bytes",
            ));
        }
        if !declared.insert(path.as_str()) {
            return Err(ValidationError::new(
                format!("/manifest/assets/{index}/path"),
                "duplicate_asset",
                "Asset path is declared more than once",
            ));
        }
        if asset.sha256.len() != 64
            || !asset
                .sha256
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(ValidationError::new(
                format!("/manifest/assets/{index}/sha256"),
                "invalid_hash",
                "Expected a lowercase SHA-256 digest",
            ));
        }
        let bytes = assets.get(path).ok_or_else(|| {
            ValidationError::new(path, "missing_asset", "Declared asset is missing")
        })?;
        if hex::encode(Sha256::digest(bytes)) != asset.sha256 {
            return Err(ValidationError::new(
                path,
                "hash_mismatch",
                "Asset bytes do not match the declared SHA-256 digest",
            ));
        }
    }
    if let Some(path) = assets.keys().find(|path| !declared.contains(path.as_str())) {
        return Err(undeclared_asset(path));
    }
    Ok(())
}

/// Verifies that every entry illustration and thumbnail is a decodable static image.
pub fn verify_illustrations(
    pack: &Pack,
    assets: &BTreeMap<String, Vec<u8>>,
) -> Result<(), ValidationError> {
    let paths: BTreeSet<_> = pack
        .entries
        .iter()
        .flat_map(|entry| &entry.illustrations)
        .map(|illustration| &illustration.path)
        .collect();
    for path in paths {
        let bytes = assets.get(path).ok_or_else(|| {
            ValidationError::new(path, "missing_asset", "Declared illustration is missing")
        })?;
        validate_illustration(path, bytes)
            .map_err(|message| ValidationError::new(path, "invalid_illustration", message))?;
    }
    let thumbnails: BTreeSet<_> = pack
        .entries
        .iter()
        .filter_map(|entry| entry.thumbnail.as_ref())
        .collect();
    for path in thumbnails {
        let bytes = assets.get(path).ok_or_else(|| {
            ValidationError::new(path, "missing_asset", "Declared thumbnail is missing")
        })?;
        validate_thumbnail(bytes)
            .map_err(|message| ValidationError::new(path, "invalid_thumbnail", message))?;
    }
    Ok(())
}

const THUMBNAIL_BYTES: usize = 24 * 1024;
const THUMBNAIL_DIMENSION: u32 = 320;

fn validate_thumbnail(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() > THUMBNAIL_BYTES {
        return Err("Thumbnail exceeds 24 KiB");
    }
    let decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(|_| "Thumbnail must be WebP")?;
    if decoder.has_animation() {
        return Err("Thumbnail must be static");
    }
    if decoder.dimensions() != (THUMBNAIL_DIMENSION, THUMBNAIL_DIMENSION) {
        return Err("Thumbnail must be 320 × 320 pixels");
    }
    decode_illustration(decoder, Limits::default())
}

fn validate_illustration(path: &str, bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() as u64 > MAX_MEMBER_BYTES {
        return Err("Illustration file exceeds 32 MiB");
    }
    let extension = path.rsplit_once('.').map(|(_, extension)| extension);
    let input = Cursor::new(bytes);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_DECODER_ALLOC);

    const INVALID_IMAGE: &str = "Illustration is invalid or exceeds the image limits";
    const ANIMATED_IMAGE: &str = "Illustration must be a static image";
    match (extension, image::guess_format(bytes)) {
        (Some("png"), Ok(ImageFormat::Png)) => {
            let decoder =
                PngDecoder::with_limits(input, limits.clone()).map_err(|_| INVALID_IMAGE)?;
            if decoder.is_apng().map_err(|_| INVALID_IMAGE)? {
                return Err(ANIMATED_IMAGE);
            }
            decode_illustration(decoder, limits)
        }
        (Some("jpg" | "jpeg"), Ok(ImageFormat::Jpeg)) => {
            let decoder = JpegDecoder::new(input).map_err(|_| INVALID_IMAGE)?;
            decode_illustration(decoder, limits)
        }
        (Some("webp"), Ok(ImageFormat::WebP)) => {
            let decoder = WebPDecoder::new(input).map_err(|_| INVALID_IMAGE)?;
            if decoder.has_animation() {
                return Err(ANIMATED_IMAGE);
            }
            decode_illustration(decoder, limits)
        }
        _ => Err("Illustration bytes must match a .png, .jpg, .jpeg or .webp extension"),
    }
}

fn decode_illustration(mut decoder: impl ImageDecoder, limits: Limits) -> Result<(), &'static str> {
    decoder
        .set_limits(limits)
        .map_err(|_| "Illustration exceeds the 4096 × 4096 pixel limit")?;
    let size = decoder.total_bytes();
    if size == 0 || size > MAX_IMAGE_PIXEL_BYTES {
        return Err("Illustration exceeds the 64 MiB decoded pixel limit or is empty");
    }
    let mut pixels = vec![0; size as usize];
    decoder
        .read_image(&mut pixels)
        .map_err(|_| "Illustration pixels could not be decoded")
}

fn inspect_archive(
    bytes: &[u8],
) -> Result<(Archive<'_>, BTreeMap<String, usize>), ValidationError> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(ValidationError::new(
            "archive",
            "archive_too_large",
            "ZIP exceeds 32 MiB",
        ));
    }
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|error| invalid_zip("archive", error))?;
    if archive.has_duplicate_names() {
        return Err(ValidationError::new(
            "archive",
            "duplicate_member",
            "ZIP contains a repeated member name",
        ));
    }
    if archive.len() > MAX_MEMBERS {
        return Err(ValidationError::new(
            "archive",
            "too_many_members",
            "ZIP exceeds 1024 members",
        ));
    }
    let mut unpacked = 0;
    let mut members = BTreeMap::new();
    for index in 0..archive.len() {
        let member = archive
            .by_index_data(index)
            .map_err(|error| invalid_zip("archive", error))?;
        let path = std::str::from_utf8(member.name_raw()).map_err(|_| {
            ValidationError::new(
                "archive",
                "invalid_member_path",
                "ZIP member name must be UTF-8",
            )
        })?;
        if member
            .name()
            .map_err(|error| invalid_zip("archive", error))?
            != path
        {
            return Err(ValidationError::new(
                "archive",
                "invalid_member_path",
                "ZIP member name encoding is ambiguous",
            ));
        }
        if path != MANIFEST && path != ENTRIES && !is_asset_path(path) {
            return Err(ValidationError::new(
                path,
                "unexpected_member",
                "Expected manifest.json, entries.json or a safe path under assets/ with at most 1024 UTF-8 bytes",
            ));
        }
        if !member.is_file()
            || member
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        {
            return Err(ValidationError::new(
                path,
                "invalid_member_type",
                "Only regular file members are accepted",
            ));
        }
        if member.encrypted()
            || !matches!(
                member.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err(ValidationError::new(
                path,
                "unsupported_member",
                "Use stored or deflate compression without encryption",
            ));
        }
        let size = member.size();
        if size > MAX_MEMBER_BYTES {
            return Err(ValidationError::new(
                path,
                "member_too_large",
                "ZIP member exceeds 32 MiB uncompressed",
            ));
        }
        unpacked += size;
        if unpacked > MAX_UNPACKED_BYTES {
            return Err(ValidationError::new(
                "archive",
                "archive_too_large",
                "ZIP exceeds 64 MiB uncompressed",
            ));
        }
        members.insert(path.to_owned(), index);
    }
    for path in [MANIFEST, ENTRIES] {
        if !members.contains_key(path) {
            return Err(ValidationError::new(
                path,
                "missing_member",
                "Required ZIP member is missing",
            ));
        }
    }
    archive
        .validate_header_consistency()
        .map_err(|error| invalid_zip("archive", error))?;
    Ok((archive, members))
}

fn read_json_member(
    archive: &mut Archive<'_>,
    members: &mut BTreeMap<String, usize>,
    path: &str,
) -> Result<Value, Vec<ValidationError>> {
    let index = members.remove(path).ok_or_else(|| {
        vec![ValidationError::new(
            path,
            "missing_member",
            "Required ZIP member is missing",
        )]
    })?;
    let bytes = read_member(archive, index, path).map_err(|error| vec![error])?;
    serde_json::from_slice(&bytes).map_err(|error| {
        vec![ValidationError::new(
            path,
            "invalid_json",
            error.to_string(),
        )]
    })
}

fn read_member(
    archive: &mut Archive<'_>,
    index: usize,
    path: &str,
) -> Result<Vec<u8>, ValidationError> {
    let file = archive
        .by_index(index)
        .map_err(|error| invalid_zip(path, error))?;
    let size = file.size();
    let mut bytes = Vec::new();
    file.take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| invalid_zip(path, error))?;
    if bytes.len() as u64 != size {
        return Err(ValidationError::new(
            path,
            "member_size_mismatch",
            "Uncompressed member length does not match the ZIP header",
        ));
    }
    Ok(bytes)
}

fn undeclared_asset(path: &str) -> ValidationError {
    ValidationError::new(
        path,
        "undeclared_asset",
        "Archive contains an undeclared asset",
    )
}

fn invalid_zip(path: &str, error: impl std::fmt::Display) -> ValidationError {
    ValidationError::new(path, "invalid_zip", error.to_string())
}
