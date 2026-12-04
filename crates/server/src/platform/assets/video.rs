use std::{io, path::PathBuf, process::Stdio, sync::Arc, time::Duration};

use axum::{
    Extension,
    body::Body,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tokio::{
    fs::{self, File},
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    process::Command,
    sync::Semaphore,
    time::{interval, timeout},
};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use super::{
    ASSET_CREATED, Asset, MODULE, Problem, Result, audit, authenticate, authorize, campaigns,
    file_headers, notify_change, require_module, upload_name,
};

pub(in crate::platform) const UPLOAD_PATH: &str = "/api/v1/campaigns/{campaign}/assets/video";
const MIB: u64 = 1024 * 1024;
const MAX_DURATION_MS: u64 = 1_800_000;
const MIN_FREE_BYTES: u64 = 256 * MIB;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const ORPHAN_AGE: Duration = Duration::from_secs(2 * 60 * 60);
const QUOTA_LOCK: i64 = 0x4752494D_56494445;
const FORMAT_ERROR: &str = "Usa un video MP4 (H.264 e AAC) o WebM (VP8/VP9 e Opus/Vorbis), fino a 1920 × 1080 o 1080 × 1920 e 30 minuti.";

#[derive(Clone)]
pub struct MediaStore(Arc<Storage>);

struct Storage {
    directory: PathBuf,
    file_limit: u64,
    quota: u64,
    slots: Semaphore,
    concurrency: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MediaLimits {
    max_video_bytes: u64,
    quota_bytes: u64,
    available_bytes: u64,
    concurrent_uploads: usize,
    max_duration_ms: u64,
}

impl MediaStore {
    pub fn from_env() -> io::Result<Option<Self>> {
        let Some(directory) = std::env::var_os("GRIMORIA_MEDIA_DIR").filter(|p| !p.is_empty())
        else {
            return Ok(None);
        };
        let number = |name, default, min, max| -> io::Result<u64> {
            match std::env::var(name) {
                Err(std::env::VarError::NotPresent) => Ok(default),
                Ok(value) => value
                    .parse::<u64>()
                    .ok()
                    .filter(|value| (min..=max).contains(value))
                    .ok_or_else(|| io::Error::other(format!("Invalid {name}"))),
                Err(error) => Err(io::Error::other(error)),
            }
        };
        let file_mib = number("GRIMORIA_MEDIA_FILE_MIB", 256, 1, 1024)?;
        let quota_mib = number("GRIMORIA_MEDIA_QUOTA_MIB", 8192, file_mib, 1024 * 1024)?;
        let concurrency = number("GRIMORIA_MEDIA_UPLOADS", 2, 1, 8)? as usize;
        Self::new(
            directory.into(),
            file_mib * MIB,
            quota_mib * MIB,
            concurrency,
        )
        .map(Some)
    }

    pub fn new(
        directory: PathBuf,
        file_limit: u64,
        quota: u64,
        concurrency: usize,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(&directory)?;
        let directory = directory.canonicalize()?;
        // Check write access when starting, before an upload can be offered.
        let check = directory.join(format!("{}.part", Uuid::new_v4()));
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&check)?;
        std::fs::remove_file(check)?;
        Ok(Self(Arc::new(Storage {
            directory,
            file_limit,
            quota,
            slots: Semaphore::new(concurrency),
            concurrency,
        })))
    }

    fn path(&self, id: Uuid, extension: &str) -> PathBuf {
        self.0.directory.join(format!("{id}.{extension}"))
    }

    fn free_bytes(&self) -> Result<u64> {
        let usage = rustix::fs::statvfs(&self.0.directory).map_err(|_| Problem::internal())?;
        Ok(usage.f_bavail.saturating_mul(usage.f_frsize))
    }

    pub async fn maintain(self, db: PgPool) {
        let mut schedule = interval(Duration::from_secs(15 * 60));
        loop {
            schedule.tick().await;
            if self.collect_orphans(&db).await.is_err() {
                eprintln!("Media volume cleanup failed");
            }
        }
    }

    async fn collect_orphans(&self, db: &PgPool) -> Result<()> {
        let mut dir = fs::read_dir(&self.0.directory)
            .await
            .map_err(|_| Problem::internal())?;
        while let Some(file) = dir.next_entry().await.map_err(|_| Problem::internal())? {
            let path = file.path();
            let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| Uuid::parse_str(s).ok())
            else {
                continue;
            };
            let Some(kind @ ("part" | "media")) = path.extension().and_then(|s| s.to_str()) else {
                continue;
            };
            if path != self.path(id, kind) {
                continue;
            }
            let old = file.metadata().await.ok().is_some_and(|meta| {
                meta.is_file()
                    && meta
                        .modified()
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age > ORPHAN_AGE)
            });
            if !old {
                continue;
            }
            if kind == "media" {
                let mut tx = db.begin().await?;
                sqlx::query("SELECT pg_advisory_xact_lock($1)")
                    .bind(QUOTA_LOCK)
                    .execute(&mut *tx)
                    .await?;
                let present: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT FROM grimoria.assets WHERE id = $1 AND duration_ms IS NOT NULL)",
                )
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
                if !present {
                    self.unlink(&path).await?;
                }
                tx.commit().await?;
            } else {
                self.unlink(&path).await?;
            }
        }
        Ok(())
    }

    pub(super) async fn remove(&self, id: Uuid) {
        if self.unlink(&self.path(id, "media")).await.is_err() {
            eprintln!("Media file deletion deferred to cleanup");
        }
    }

    async fn unlink(&self, path: &std::path::Path) -> Result<()> {
        match fs::remove_file(path).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(Problem::internal()),
        }
    }
}

fn storage(extension: Option<Extension<MediaStore>>) -> Result<MediaStore> {
    extension.map(|Extension(value)| value).ok_or_else(|| {
        Problem::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "media_storage_unavailable",
            "Lo storage video non è configurato su questo server.",
        )
    })
}

pub(super) async fn limits(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    store: Option<Extension<MediaStore>>,
    headers: HeaderMap,
) -> Result<axum::Json<MediaLimits>> {
    let mut tx = db.begin().await?;
    authorize(&mut tx, &headers, campaign, true).await?;
    let store = storage(store)?;
    let used = video_usage(&mut tx).await?;
    tx.commit().await?;
    Ok(axum::Json(MediaLimits {
        max_video_bytes: store.0.file_limit,
        quota_bytes: store.0.quota,
        available_bytes: store
            .0
            .quota
            .saturating_sub(used)
            .min(store.free_bytes()?.saturating_sub(MIN_FREE_BYTES) / store.0.concurrency as u64),
        concurrent_uploads: store.0.concurrency,
        max_duration_ms: MAX_DURATION_MS,
    }))
}

async fn video_usage(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<u64> {
    let used: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum(size_bytes), 0) FROM grimoria.assets WHERE duration_ms IS NOT NULL",
    )
    .fetch_one(&mut **tx)
    .await?;
    u64::try_from(used).map_err(|_| Problem::internal())
}

fn storage_full() -> Problem {
    Problem::new(
        StatusCode::INSUFFICIENT_STORAGE,
        "media_storage_full",
        "Spazio o quota video esauriti.",
    )
}

fn transfer_error() -> Problem {
    Problem::bad("Caricamento incompleto. Seleziona il file e riprova.")
}

fn header_text<'a>(headers: &'a HeaderMap, name: &'static str) -> Result<&'a str> {
    headers
        .get(name)
        .and_then(|header| header.to_str().ok())
        .ok_or_else(transfer_error)
}

fn upload_details(headers: &HeaderMap) -> Result<(String, &'static str, u64)> {
    let raw = header_text(headers, "x-grimoria-filename")?;
    let name = url::form_urlencoded::parse(raw.as_bytes())
        .next()
        .filter(|(_, value)| value.is_empty())
        .map(|(key, _)| key)
        .ok_or_else(transfer_error)?;
    let name = upload_name(&name)?.to_owned();
    let mime = match std::path::Path::new(&name)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => return Err(Problem::bad(FORMAT_ERROR)),
    };
    let size = header_text(headers, "x-grimoria-size")?
        .parse::<u64>()
        .ok()
        .filter(|size| *size > 0)
        .ok_or_else(transfer_error)?;
    if headers.contains_key(header::CONTENT_LENGTH)
        && header_text(headers, "content-length")?.parse::<u64>().ok() != Some(size)
    {
        return Err(transfer_error());
    }
    Ok((name, mime, size))
}

struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        // Also runs when the HTTP service future is dropped by the transport.
        // Process termination is handled by the age-based maintenance pass.
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn receive(body: Body, file: &mut File, size: u64) -> Result<()> {
    let mut count = 0;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = timeout(Duration::from_secs(30), stream.next())
        .await
        .map_err(|_| transfer_error())?
    {
        let chunk = chunk.map_err(|_| transfer_error())?;
        count += chunk.len() as u64;
        if count > size {
            return Err(transfer_error());
        }
        file.write_all(&chunk).await.map_err(|_| storage_full())?;
    }
    if count != size {
        return Err(transfer_error());
    }
    file.sync_all().await.map_err(|_| storage_full())
}

pub(super) async fn upload(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    store: Option<Extension<MediaStore>>,
    request: Request,
) -> Result<(StatusCode, axum::Json<Asset>)> {
    let actor = authenticate(&db, request.headers()).await?;
    if campaigns::role(&db, campaign, actor.id).await? != "dm" {
        return Err(Problem::forbidden());
    }
    require_module(&db, campaign, MODULE).await?;
    let store = storage(store)?;
    if header_text(request.headers(), "content-type")? != "application/octet-stream" {
        return Err(Problem::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "Invia il file video direttamente.",
        ));
    }
    let (headers, body) = request.into_parts();
    let (name, mime, size) = upload_details(&headers.headers)?;
    let size_sql = i32::try_from(size)
        .ok()
        .filter(|_| size <= store.0.file_limit)
        .ok_or_else(|| {
            Problem::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "media_too_large",
                "Il video supera il limite per file.",
            )
        })?;
    let _slot = store
        .0
        .slots
        .try_acquire()
        .map_err(|_| Problem::rate_limited())?;
    let mut tx = db.begin().await?;
    let used = video_usage(&mut tx).await?;
    tx.commit().await?;
    if store.0.quota.saturating_sub(used) < size
        || store.free_bytes()?.saturating_sub(MIN_FREE_BYTES)
            < size.saturating_mul(store.0.concurrency as u64)
    {
        return Err(storage_full());
    }

    let id = Uuid::new_v4();
    let path = store.path(id, "part");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .await
        .map_err(|_| storage_full())?;
    let temporary = Temporary(path);
    timeout(TRANSFER_TIMEOUT, receive(body, &mut file, size))
        .await
        .map_err(|_| transfer_error())??;
    drop(file);
    let duration = probe(&temporary.0, mime).await?;

    let mut tx = db.begin().await?;
    let actor = authorize(&mut tx, &headers.headers, campaign, true).await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(QUOTA_LOCK)
        .execute(&mut *tx)
        .await?;
    if store.0.quota.saturating_sub(video_usage(&mut tx).await?) < size {
        return Err(storage_full());
    }
    let asset: Asset = sqlx::query_as(
        "INSERT INTO grimoria.assets
           (id, campaign_id, uploaded_by, name, media_type, video_size_bytes, duration_ms, audience)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'private')
         RETURNING id, name, media_type, size_bytes, audience, character_id, duration_ms",
    )
    .bind(id)
    .bind(campaign)
    .bind(actor)
    .bind(name)
    .bind(mime)
    .bind(size_sql)
    .bind(duration)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, actor, Some(campaign), "asset.upload", id).await?;
    notify_change(&mut tx, campaign, ASSET_CREATED, false, []).await?;

    // Order file durability before the database commit. A failed or interrupted
    // commit can leave an orphan, but never a confirmed row with a partial file.
    fs::rename(&temporary.0, store.path(id, "media"))
        .await
        .map_err(|_| storage_full())?;
    File::open(&store.0.directory)
        .await
        .map_err(|_| Problem::internal())?
        .sync_all()
        .await
        .map_err(|_| Problem::internal())?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, axum::Json(asset)))
}

#[derive(Deserialize)]
struct Probe {
    streams: Vec<Track>,
    format: Format,
}

#[derive(Deserialize)]
struct Track {
    codec_type: String,
    codec_name: String,
    width: Option<u32>,
    height: Option<u32>,
    pix_fmt: Option<String>,
    nb_read_packets: Option<String>,
}

#[derive(Deserialize)]
struct Format {
    duration: String,
    tags: Option<FormatTags>,
}

#[derive(Deserialize)]
struct FormatTags {
    major_brand: Option<String>,
}

async fn probe(path: &std::path::Path, mime: &str) -> Result<i64> {
    let mp4 = mime == "video/mp4";
    verify_container(path, mp4).await?;
    let mut command = Command::new("ffprobe");
    command.args([
        "-v",
        "error",
        "-max_alloc",
        "67108864",
        "-probesize",
        "5000000",
        "-analyzeduration",
        "3000000",
        "-protocol_whitelist",
        "file",
        "-f",
        if mp4 { "mov" } else { "matroska" },
    ]);
    if mp4 {
        command.args(["-enable_drefs", "0", "-use_absolute_path", "0"]);
    }
    let mut child = command.args([
        "-read_intervals", "%+1", "-count_packets", "-show_entries",
        "format=duration:format_tags=major_brand:stream=codec_type,codec_name,width,height,pix_fmt,nb_read_packets",
        "-of", "json", "-i",
    ])
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| Problem::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "media_validation_unavailable",
            "Il validatore video del server non è disponibile.",
        ))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(Problem::internal)?
        .take(65_537);
    let mut output = Vec::new();
    let valid = timeout(PROBE_TIMEOUT, async {
        stdout.read_to_end(&mut output).await?;
        if output.len() > 65_536 {
            return Ok(false);
        }
        child.wait().await.map(|status| status.success())
    })
    .await;
    if !matches!(valid, Ok(Ok(true))) {
        return Err(Problem::bad(FORMAT_ERROR));
    }
    let probe: Probe = serde_json::from_slice(&output).map_err(|_| Problem::bad(FORMAT_ERROR))?;
    probe_duration(probe, mp4).ok_or_else(|| Problem::bad(FORMAT_ERROR))
}

async fn verify_container(path: &std::path::Path, mp4: bool) -> Result<()> {
    let mut header = Vec::new();
    File::open(path)
        .await
        .map_err(|_| Problem::internal())?
        .take(4096)
        .read_to_end(&mut header)
        .await
        .map_err(|_| Problem::internal())?;
    let valid = if mp4 {
        header.get(4..8) == Some(b"ftyp")
    } else {
        webm_doctype(&header)
    };
    if !valid {
        return Err(Problem::bad(FORMAT_ERROR));
    }
    Ok(())
}

fn read_ebml_number(bytes: &[u8], keep_marker: bool) -> Option<(u64, &[u8])> {
    let first = *bytes.first()?;
    let width = first.leading_zeros() as usize + 1;
    if width > 8 {
        return None;
    }
    let (prefix, rest) = bytes.split_at_checked(width)?;
    let mut value = if keep_marker {
        first
    } else {
        first & ((0xff_u16 >> width) as u8)
    } as u64;
    for byte in &prefix[1..] {
        value = (value << 8) | u64::from(*byte);
    }
    Some((value, rest))
}

fn webm_doctype(bytes: &[u8]) -> bool {
    let Some(rest) = bytes.strip_prefix(&[0x1a, 0x45, 0xdf, 0xa3]) else {
        return false;
    };
    let Some((length, rest)) = read_ebml_number(rest, false) else {
        return false;
    };
    let Some(mut header) = usize::try_from(length)
        .ok()
        .and_then(|size| rest.get(..size))
    else {
        return false;
    };
    while !header.is_empty() {
        let Some((id, rest)) = read_ebml_number(header, true) else {
            return false;
        };
        let Some((length, rest)) = read_ebml_number(rest, false) else {
            return false;
        };
        let Some((value, rest)) = usize::try_from(length)
            .ok()
            .and_then(|size| rest.split_at_checked(size))
        else {
            return false;
        };
        if id == 0x4282 {
            return value == b"webm";
        }
        header = rest;
    }
    false
}

fn probe_duration(probe: Probe, mp4: bool) -> Option<i64> {
    if mp4 {
        let brand = probe.format.tags?.major_brand?;
        if !matches!(brand.as_str(), "isom" | "mp41" | "mp42" | "avc1" | "M4V ")
            && !brand
                .as_bytes()
                .strip_prefix(b"iso")
                .is_some_and(|rest| rest.len() == 1 && rest[0].is_ascii_digit())
        {
            return None;
        }
    }
    let mut video = 0;
    let mut audio = 0;
    for track in probe.streams {
        match (track.codec_type.as_str(), mp4, track.codec_name.as_str()) {
            ("video", true, "h264") | ("video", false, "vp8" | "vp9") => {
                let (width, height) = (track.width?, track.height?);
                if width.min(height) == 0
                    || width.max(height) > 1920
                    || width.min(height) > 1080
                    || !matches!(track.pix_fmt.as_deref(), Some("yuv420p" | "yuvj420p"))
                    || track.nb_read_packets?.parse::<u64>().ok()? == 0
                {
                    return None;
                }
                video += 1;
            }
            ("audio", true, "aac") | ("audio", false, "opus" | "vorbis") => audio += 1,
            _ => return None,
        }
    }
    let duration_ms = (probe.format.duration.parse::<f64>().ok()? * 1000.0).floor();
    if video == 1 && audio <= 1 && (1.0..=MAX_DURATION_MS as f64).contains(&duration_ms) {
        Some(duration_ms as i64)
    } else {
        None
    }
}

fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (unit, range) = value.trim().split_once('=')?;
    if !unit.eq_ignore_ascii_case("bytes") || size == 0 {
        return None;
    }
    let (from, to) = range.split_once('-')?;
    let number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<u64>().ok())
            .flatten()
    };
    let last = size - 1;
    if from.is_empty() {
        let suffix = number(to)?.checked_sub(1)?;
        return Some((last.saturating_sub(suffix), last));
    }
    let start = number(from)?;
    let end = if to.is_empty() {
        last
    } else {
        number(to)?.min(last)
    };
    (start <= end).then_some((start, end))
}

pub(super) async fn content(
    store: Option<Extension<MediaStore>>,
    id: Uuid,
    name: &str,
    mime: &str,
    size: u64,
    headers: &HeaderMap,
) -> Result<Response> {
    let store = storage(store)?;
    let range = headers
        .get(header::RANGE)
        .filter(|_| !headers.contains_key(header::IF_RANGE));
    let (status, start, end) = if let Some(value) = range {
        let Some((start, end)) = value
            .to_str()
            .ok()
            .and_then(|value| parse_range(value, size))
        else {
            let mut response = Problem::new(
                StatusCode::RANGE_NOT_SATISFIABLE,
                "invalid_range",
                "Intervallo del video non disponibile.",
            )
            .into_response();
            response.headers_mut().insert(
                header::CONTENT_RANGE,
                range_header(format!("bytes */{size}"))?,
            );
            response
                .headers_mut()
                .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            return Ok(response);
        };
        (StatusCode::PARTIAL_CONTENT, start, end)
    } else {
        (
            StatusCode::OK,
            0,
            size.checked_sub(1).ok_or_else(Problem::internal)?,
        )
    };

    let mut file = File::open(store.path(id, "media"))
        .await
        .map_err(|_| Problem::missing())?;
    if file
        .metadata()
        .await
        .map_err(|_| Problem::internal())?
        .len()
        != size
    {
        return Err(Problem::missing());
    }
    file.seek(io::SeekFrom::Start(start))
        .await
        .map_err(|_| Problem::internal())?;
    let length = end - start + 1;
    let mut response = (
        status,
        file_headers(name, mime)?,
        Body::from_stream(ReaderStream::with_capacity(file.take(length), 64 * 1024)),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    response
        .headers_mut()
        .insert(header::CONTENT_LENGTH, range_header(length.to_string())?);
    if status == StatusCode::PARTIAL_CONTENT {
        response.headers_mut().insert(
            header::CONTENT_RANGE,
            range_header(format!("bytes {start}-{end}/{size}"))?,
        );
    }
    Ok(response)
}

fn range_header(value: String) -> Result<HeaderValue> {
    HeaderValue::try_from(value).map_err(|_| Problem::internal())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_single_http_byte_ranges() {
        for (request, expected) in [
            ("bytes=0-3", Some((0, 3))),
            ("bytes=4-", Some((4, 9))),
            ("bytes=-3", Some((7, 9))),
            ("bytes=-12", Some((0, 9))),
            ("ByTeS=8-20", Some((8, 9))),
            ("bytes=10-", None),
            ("bytes=9-8", None),
            ("bytes=-0", None),
            ("bytes=1-2,4-5", None),
            ("items=0-1", None),
            ("bytes=+1-3", None),
        ] {
            assert_eq!(parse_range(request, 10), expected, "{request}");
        }
    }
}
