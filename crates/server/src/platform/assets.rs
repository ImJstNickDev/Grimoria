mod video;
pub use video::MediaStore;
pub(super) use video::UPLOAD_PATH;

use std::{fmt::Write as _, io::Cursor, path::Path as FilePath, time::Duration};

use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, FromRequest, Path, Request, State, rejection::JsonRejection},
    handler::Handler,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, put},
};
use base64::{Engine as _, engine::general_purpose};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, metadata::Orientation};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::{
    Problem, Result,
    auth::{authenticate, authenticate_in},
    campaigns,
    events::{PROJECTION_CHANGED, audit, changed, changed_for},
    options::{require_module, require_module_tx},
};

const ASSET_CREATED: &str = "assets.created";
const MODULE: &str = "campaign-assets";
const MAX_BYTES: usize = 5 * 1024 * 1024;
pub(super) const MAX_UPLOAD_BODY: usize = MAX_BYTES.div_ceil(3) * 4 + 4096;
const MAX_IMAGE_DIMENSION: u32 = 4096;

pub(super) static UPLOAD_SLOTS: Semaphore = Semaphore::const_new(2);

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route(UPLOAD_PATH, put(video::upload))
        .route(
            "/api/v1/campaigns/{campaign}/assets/media-limits",
            get(video::limits),
        )
        .route(
            "/api/v1/campaigns/{campaign}/assets",
            get(list).post(upload.layer(DefaultBodyLimit::max(MAX_UPLOAD_BODY))),
        )
        .route(
            "/api/v1/campaigns/{campaign}/assets/{asset}/content",
            get(content),
        )
        .route(
            "/api/v1/campaigns/{campaign}/assets/{asset}/audience",
            put(set_audience),
        )
        .route(
            "/api/v1/campaigns/{campaign}/assets/{asset}",
            delete(remove),
        )
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Asset {
    id: Uuid,
    name: String,
    media_type: String,
    size_bytes: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    audience: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    character_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<i64>,
}

#[derive(Serialize)]
struct AssetList {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Upload {
    name: String,
    media_type: String,
    content: String,
    #[serde(default)]
    audience: Audience,
    character_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetAudience {
    audience: Audience,
    character_id: Option<Uuid>,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Audience {
    #[default]
    Private,
    Campaign,
    Character,
}

impl Audience {
    fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Campaign => "campaign",
            Self::Character => "character",
        }
    }
}

async fn list(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<AssetList>> {
    let mut tx = db.begin().await?;
    let actor = authorize(&mut tx, &headers, campaign, false).await?;
    let assets = sqlx::query_as(
        "SELECT id, name, media_type, size_bytes, audience, character_id, duration_ms
         FROM grimoria.readable_assets asset
         WHERE campaign_id = $1 AND account_id = $2
           AND NOT EXISTS (
               SELECT FROM grimoria.narrative_chat_uploads upload WHERE upload.asset_id = asset.id
           )
         ORDER BY created_at DESC, id",
    )
    .bind(campaign)
    .bind(actor)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(AssetList { assets }))
}

async fn content(
    State(db): State<PgPool>,
    Path((campaign, asset)): Path<(Uuid, Uuid)>,
    store: Option<Extension<MediaStore>>,
    headers: HeaderMap,
) -> Result<Response> {
    let mut tx = db.begin().await?;
    let actor = authorize(&mut tx, &headers, campaign, false).await?;
    let (name, media_type, bytes, size): (String, String, Option<Vec<u8>>, i32) = sqlx::query_as(
        "SELECT name, media_type, content, size_bytes FROM grimoria.readable_assets
         WHERE campaign_id = $1 AND account_id = $2 AND id = $3",
    )
    .bind(campaign)
    .bind(actor)
    .bind(asset)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::missing)?;
    tx.commit().await?;

    match bytes {
        Some(bytes) => file_response(&name, &media_type, bytes),
        None => video::content(store, asset, &name, &media_type, size as u64, &headers).await,
    }
}

pub(super) fn file_response(name: &str, media_type: &str, bytes: Vec<u8>) -> Result<Response> {
    Ok((file_headers(name, media_type)?, bytes).into_response())
}

fn file_headers(name: &str, media_type: &str) -> Result<[(header::HeaderName, HeaderValue); 7]> {
    let content_type = match media_type {
        "text/plain" => HeaderValue::from_static("text/plain; charset=utf-8"),
        _ => HeaderValue::from_str(media_type).map_err(|_| Problem::internal())?,
    };
    let disposition = disposition(
        name,
        media_type.starts_with("image/") || media_type.starts_with("video/"),
    );
    Ok([
        (header::CONTENT_TYPE, content_type),
        (header::CONTENT_DISPOSITION, disposition),
        (
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; default-src 'none'"),
        ),
        (
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("same-origin"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ),
    ])
}

async fn upload(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    request: Request,
) -> Result<(StatusCode, Json<Asset>)> {
    let actor = authenticate(&db, request.headers()).await?;
    if campaigns::role(&db, campaign, actor.id).await? != "dm" {
        return Err(Problem::forbidden());
    }
    require_module(&db, campaign, MODULE).await?;
    let permit = tokio::time::timeout(Duration::from_secs(5), UPLOAD_SLOTS.acquire())
        .await
        .map_err(|_| Problem::rate_limited())?
        .map_err(|_| Problem::internal())?;
    let headers = request.headers().clone();
    let Json(input) = Json::<Upload>::from_request(request, &db)
        .await
        .map_err(bad_json)?;

    let ((name, media_type, bytes), _permit) = tokio::task::spawn_blocking(move || {
        validate_upload(input.name, input.media_type, input.content).map(|upload| (upload, permit))
    })
    .await
    .map_err(|_| Problem::internal())??;

    let mut tx = db.begin().await?;
    let actor = authorize(&mut tx, &headers, campaign, true).await?;
    let character_account =
        validate_audience(&mut tx, campaign, input.audience, input.character_id).await?;
    let id = Uuid::new_v4();
    let asset: Asset = sqlx::query_as(
        "INSERT INTO grimoria.assets
           (id, campaign_id, uploaded_by, name, media_type, content, audience, character_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING id, name, media_type, size_bytes, audience, character_id, duration_ms",
    )
    .bind(id)
    .bind(campaign)
    .bind(actor)
    .bind(name)
    .bind(media_type)
    .bind(bytes)
    .bind(input.audience.as_str())
    .bind(input.character_id)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, actor, Some(campaign), "asset.upload", id).await?;
    notify_change(
        &mut tx,
        campaign,
        ASSET_CREATED,
        input.audience == Audience::Campaign,
        [character_account],
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(asset)))
}

async fn set_audience(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<SetAudience>, JsonRejection>,
) -> Result<Json<Asset>> {
    let mut tx = db.begin().await?;
    let actor = authorize(&mut tx, &headers, campaign, true).await?;
    let Json(input) = input.map_err(bad_json)?;
    let old = lock_asset(&mut tx, campaign, id).await?;
    let new_account =
        validate_audience(&mut tx, campaign, input.audience, input.character_id).await?;
    if old.audience.as_deref() == Some(input.audience.as_str())
        && old.character_id == input.character_id
    {
        tx.commit().await?;
        return Ok(Json(old));
    }
    if old.duration_ms.is_some() && input.audience != Audience::Private {
        return Err(Problem::conflict(
            "Pubblica i video dalla Diretta per scegliere i destinatari.",
        ));
    }
    if old.audience.as_deref() == Some("private")
        && input.audience != Audience::Private
        && narrative_attachment(&mut tx, campaign, id).await?
    {
        return Err(Problem::conflict(
            "Gestisci il pubblico di questo allegato attraverso il contenuto RTDungeon.",
        ));
    }
    let old_account = asset_character_account(&mut tx, campaign, old.character_id).await?;
    let updated = sqlx::query_as(
        "UPDATE grimoria.assets SET audience = $1, character_id = $2
         WHERE campaign_id = $3 AND id = $4
         RETURNING id, name, media_type, size_bytes, audience, character_id, duration_ms",
    )
    .bind(input.audience.as_str())
    .bind(input.character_id)
    .bind(campaign)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, actor, Some(campaign), "asset.audience", id).await?;
    notify_change(
        &mut tx,
        campaign,
        PROJECTION_CHANGED,
        old.audience.as_deref() == Some("campaign") || input.audience == Audience::Campaign,
        [old_account, new_account],
    )
    .await?;
    tx.commit().await?;
    Ok(Json(updated))
}

async fn remove(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    store: Option<Extension<MediaStore>>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let mut tx = db.begin().await?;
    let actor = authorize(&mut tx, &headers, campaign, true).await?;
    let asset = lock_asset(&mut tx, campaign, id).await?;
    if narrative_attachment(&mut tx, campaign, id).await? {
        return Err(Problem::conflict(
            "L’allegato è utilizzato da contenuti narrativi.",
        ));
    }
    let old: (String, Option<Uuid>) = sqlx::query_as(
        "DELETE FROM grimoria.assets WHERE campaign_id = $1 AND id = $2
         RETURNING audience, character_id",
    )
    .bind(campaign)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::missing)?;
    let recipient = asset_character_account(&mut tx, campaign, old.1).await?;
    audit(&mut tx, actor, Some(campaign), "asset.delete", id).await?;
    notify_change(
        &mut tx,
        campaign,
        PROJECTION_CHANGED,
        old.0 == "campaign",
        [recipient],
    )
    .await?;
    tx.commit().await?;
    if asset.duration_ms.is_some()
        && let Some(Extension(store)) = store
    {
        store.remove(id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn narrative_attachment(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    asset: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT FROM grimoria.narrative_documents d
             WHERE d.campaign_id = $1 AND ((d.content -> 'assetIds') ? $2::uuid::text OR jsonb_path_exists(d.content->'experience', '$.nodes[*].params.** ? (@ == $asset)',jsonb_build_object('asset',$2::uuid::text)))
         ) OR EXISTS (
             SELECT FROM grimoria.narrative_revisions r
             WHERE r.campaign_id = $1 AND ((r.content -> 'assetIds') ? $2::uuid::text OR jsonb_path_exists(r.content->'experience', '$.nodes[*].params.** ? (@ == $asset)',jsonb_build_object('asset',$2::uuid::text)))
         ) OR EXISTS (
             SELECT FROM grimoria.narrative_chat_attachments c WHERE c.asset_id = $2
         )",
    )
    .bind(campaign)
    .bind(asset)
    .fetch_one(&mut **tx)
    .await?)
}

async fn authorize(
    tx: &mut Transaction<'_, Postgres>,
    headers: &HeaderMap,
    campaign: Uuid,
    manage: bool,
) -> Result<Uuid> {
    let actor = authenticate_in(tx, headers).await?;
    let role = campaigns::role_in(tx, campaign, actor.id).await?;
    if manage && role != "dm" {
        return Err(Problem::forbidden());
    }
    require_module_tx(tx, campaign, MODULE).await?;
    Ok(actor.id)
}

async fn lock_asset(tx: &mut Transaction<'_, Postgres>, campaign: Uuid, id: Uuid) -> Result<Asset> {
    sqlx::query_as(
        "SELECT id, name, media_type, size_bytes, audience, character_id, duration_ms
         FROM grimoria.assets asset
         WHERE campaign_id = $1 AND id = $2
           AND NOT EXISTS (
               SELECT FROM grimoria.narrative_chat_uploads upload WHERE upload.asset_id = asset.id
           )
         FOR UPDATE",
    )
    .bind(campaign)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

async fn validate_audience(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    audience: Audience,
    character: Option<Uuid>,
) -> Result<Option<Uuid>> {
    match (audience, character) {
        (Audience::Character, Some(character)) => {
            let account = sqlx::query_scalar(
                "SELECT c.account_id FROM grimoria.characters c
                 JOIN grimoria.memberships m ON m.campaign_id = c.campaign_id
                   AND m.account_id = c.account_id AND m.role = 'player' AND m.revoked_at IS NULL
                 JOIN grimoria.accounts a ON a.id = c.account_id AND NOT a.suspended
                 WHERE c.campaign_id = $1 AND c.id = $2 AND c.status = 'active'
                 FOR SHARE OF c, m, a",
            )
            .bind(campaign)
            .bind(character)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(Problem::missing)?;
            Ok(Some(account))
        }
        (Audience::Character, None) | (_, Some(_)) => Err(Problem::bad(
            "Seleziona un personaggio attivo per il pubblico Personaggio.",
        )),
        _ => Ok(None),
    }
}

async fn asset_character_account(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    character: Option<Uuid>,
) -> Result<Option<Uuid>> {
    let Some(character) = character else {
        return Ok(None);
    };
    Ok(sqlx::query_scalar(
        "SELECT c.account_id FROM grimoria.characters c
         JOIN grimoria.memberships m ON m.campaign_id = c.campaign_id
            AND m.account_id = c.account_id AND m.role = 'player' AND m.revoked_at IS NULL
         JOIN grimoria.accounts a ON a.id = c.account_id AND NOT a.suspended
         WHERE c.campaign_id = $1 AND c.id = $2 AND c.status = 'active'",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?)
}

async fn notify_change(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    kind: &str,
    campaign_wide: bool,
    character_accounts: impl IntoIterator<Item = Option<Uuid>>,
) -> Result<()> {
    if campaign_wide {
        return changed(tx, campaign, kind).await;
    }
    let mut recipients: Vec<Uuid> = sqlx::query_scalar(
        "SELECT m.account_id FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
         WHERE m.campaign_id = $1 AND m.role = 'dm' AND m.revoked_at IS NULL",
    )
    .bind(campaign)
    .fetch_all(&mut **tx)
    .await?;
    recipients.extend(character_accounts.into_iter().flatten());
    recipients.sort_unstable();
    recipients.dedup();
    for account in recipients {
        changed_for(tx, campaign, account, kind).await?;
    }
    Ok(())
}

fn bad_json(error: JsonRejection) -> Problem {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return Problem::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "Il file supera il limite di 5 MiB.",
        );
    }
    Problem::bad("Dati dell’asset non validi.")
}

pub(super) fn validate_upload(
    name: String,
    media_type: String,
    encoded: String,
) -> Result<(String, String, Vec<u8>)> {
    let name = upload_name(&name)?;
    let mime = media_type.as_str();
    let extension = FilePath::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let format = match (mime, extension.as_str()) {
        ("image/png", "png") => Some(ImageFormat::Png),
        ("image/jpeg", "jpg" | "jpeg") => Some(ImageFormat::Jpeg),
        ("image/webp", "webp") => Some(ImageFormat::WebP),
        ("application/pdf", "pdf") | ("text/plain", "txt") => None,
        _ => return Err(Problem::bad("Formato o estensione non supportati.")),
    };
    let bytes = general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| Problem::bad("Contenuto del file non valido."))?;
    if !(1..=MAX_BYTES).contains(&bytes.len()) {
        return Err(Problem::bad(
            "Il file deve avere una dimensione compresa tra 1 byte e 5 MiB.",
        ));
    }
    if let Some(format) = format {
        decode_image(&bytes, format, false)?;
    } else if mime == "application/pdf" {
        if !has_pdf_structure(&bytes) {
            return Err(Problem::bad("Il file non è un PDF riconoscibile."));
        }
    } else if !std::str::from_utf8(&bytes).is_ok_and(|text| {
        text.chars()
            .all(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'))
    }) {
        return Err(Problem::bad("Il file di testo deve usare UTF-8."));
    }
    Ok((name.to_owned(), media_type, bytes))
}

fn upload_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if !(1..=150).contains(&name.chars().count())
        || name.contains(['/', '\\', ':'])
        || name.chars().any(|ch| {
            ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(Problem::bad("Nome file non valido."));
    }
    Ok(name)
}

fn decode_image(bytes: &[u8], format: ImageFormat, orient: bool) -> Result<DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits.clone());
    let invalid = |_| Problem::bad("Immagine non valida o oltre 4096 × 4096 pixel.");
    if !orient {
        return reader.decode().map_err(invalid);
    }
    let mut decoder = reader.into_decoder().map_err(invalid)?;
    let pixels = decoder.total_bytes();
    limits.reserve(pixels).map_err(invalid)?;
    decoder.set_limits(limits.clone()).map_err(invalid)?;
    let orientation = decoder.orientation().map_err(invalid)?;
    // Quarter-turns need a second pixel buffer after the decoder is dropped.
    if matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    ) {
        limits.reserve(pixels).map_err(invalid)?;
    }
    let mut image = DynamicImage::from_decoder(decoder).map_err(invalid)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Decode and re-encode identity artwork so metadata such as an image title,
/// GPS location or original author never travels with a disclosed file.
pub(super) async fn sanitize_illustration(media_type: &str, content: String) -> Result<Vec<u8>> {
    let format = match media_type {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::WebP,
        _ => return Err(Problem::bad("Usa un’immagine PNG, JPEG o WebP.")),
    };
    let permit = tokio::time::timeout(Duration::from_secs(5), UPLOAD_SLOTS.acquire())
        .await
        .map_err(|_| Problem::rate_limited())?
        .map_err(|_| Problem::internal())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let error =
            || Problem::bad("Il file deve avere una dimensione compresa tra 1 byte e 5 MiB.");
        let bytes = general_purpose::STANDARD
            .decode(content)
            .map_err(|_| Problem::bad("Contenuto del file non valido."))?;
        if !(1..=MAX_BYTES).contains(&bytes.len()) {
            return Err(error());
        }
        let image = decode_image(&bytes, format, true)?;
        let mut encoded = Cursor::new(Vec::new());
        image
            .write_to(&mut encoded, format)
            .map_err(|_| Problem::bad("Il formato dell’immagine non è compatibile."))?;
        let encoded = encoded.into_inner();
        if !(1..=MAX_BYTES).contains(&encoded.len()) {
            return Err(error());
        }
        Ok(encoded)
    })
    .await
    .map_err(|_| Problem::internal())?
}

fn has_pdf_structure(bytes: &[u8]) -> bool {
    let header = bytes.split(|byte| matches!(byte, b'\r' | b'\n')).next();
    if !matches!(
        header,
        Some([b'%', b'P', b'D', b'F', b'-', b'1', b'.', b'0'..=b'7']) | Some(b"%PDF-2.0")
    ) {
        return false;
    }

    // PDF attachments must have recognizable framing. We do not render or
    // interpret their document objects.
    let Some(body) = bytes.trim_ascii_end().strip_suffix(b"%%EOF") else {
        return false;
    };
    let marker = b"startxref";
    let Some(trailer) = body
        .windows(marker.len())
        .rposition(|window| window == marker)
    else {
        return false;
    };
    let Some(offset) = std::str::from_utf8(body[trailer + marker.len()..].trim_ascii())
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|offset| *offset < trailer)
    else {
        return false;
    };

    let mut tokens = bytes[offset..trailer]
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|token| !token.is_empty());
    let is_number = |token: &[u8]| token.iter().all(u8::is_ascii_digit);
    match tokens.next() {
        Some(b"xref") => true,
        Some(number) if is_number(number) => {
            tokens.next().is_some_and(is_number) && tokens.next() == Some(b"obj")
        }
        _ => false,
    }
}

fn disposition(name: &str, inline: bool) -> HeaderValue {
    let kind = if inline { "inline" } else { "attachment" };
    let mut fallback = String::new();
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_') {
            fallback.push(char::from(byte));
            encoded.push(char::from(byte));
        } else {
            if byte.is_ascii() || byte >= 0xc0 {
                fallback.push('_');
            }
            write!(encoded, "%{byte:02X}").expect("writing to a String");
        }
    }
    HeaderValue::from_str(&format!(
        "{kind}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
    ))
    .expect("disposition encoded as ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgb, RgbImage, codecs::jpeg::JpegEncoder};

    #[tokio::test]
    async fn portrait_preserves_exif_orientation_as_pixels_and_strips_metadata() {
        let source = RgbImage::from_fn(64, 32, |x, _| {
            if x < 32 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let mut bytes = Vec::new();
        let mut encoder = JpegEncoder::new(&mut bytes);
        // Little-endian TIFF IFD with a single Orientation SHORT equal to 6 (90° clockwise).
        let exif = b"II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder.encode_image(&source).unwrap();
        let safe = sanitize_illustration("image/jpeg", general_purpose::STANDARD.encode(bytes))
            .await
            .unwrap();
        let mut decoder = ImageReader::with_format(Cursor::new(&safe), ImageFormat::Jpeg)
            .into_decoder()
            .unwrap();
        assert!(decoder.exif_metadata().unwrap().is_none());
        let image = DynamicImage::from_decoder(decoder).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (32, 64));
        assert!(image.get_pixel(16, 8)[0] > 220);
        assert!(image.get_pixel(16, 56)[2] > 220);
    }
}
