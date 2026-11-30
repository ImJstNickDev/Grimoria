use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder, webview::NewWindowResponse};
use url::Url;

mod smoke;
mod web;
use smoke::Smoke;

#[derive(Deserialize, Serialize)]
struct Release {
    version: String,
    revision: String,
}

const INVALID_STATUS: &str = "Il server non ha restituito uno stato Grimoria valido.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StudioInfo {
    server: String,
    version: &'static str,
    revision: &'static str,
    configuration_error: Option<String>,
}

struct Studio {
    configuration: PathBuf,
    client: reqwest::Client,
    next_window: AtomicU64,
    smoke: Option<Smoke>,
}

pub fn server_address(input: &str) -> Result<Url, &'static str> {
    const INVALID: &str =
        "Indica l’origine del server con http:// o https://, per esempio https://grimoria.example.";
    let input = input.trim();
    let (_, address) = input.split_once("://").ok_or(INVALID)?;
    let authority = address.split('/').next().unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || input.contains(['\\', '?', '#'])
        || input.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(INVALID);
    }
    let url = Url::parse(input).map_err(|_| INVALID)?;
    let host = url.host_str().ok_or(INVALID)?.trim_end_matches('.');
    if !matches!(url.scheme(), "http" | "https")
        || url.path() != "/"
        || !matches!(address.split_once('/'), None | Some((_, "")))
        || matches!(
            host,
            "tauri.localhost" | "ipc.localhost" | "asset.localhost"
        )
    {
        return Err(INVALID);
    }
    Ok(url)
}

#[tauri::command]
fn studio_info(studio: State<'_, Studio>) -> StudioInfo {
    let (server, configuration_error) = match fs::read_to_string(&studio.configuration) {
        Ok(server) => (server, None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (String::new(), None),
        Err(error) => (
            String::new(),
            Some(format!(
                "Lettura della configurazione non riuscita: {error}"
            )),
        ),
    };
    StudioInfo {
        server,
        version: env!("GRIMORIA_STUDIO_VERSION"),
        revision: env!("GRIMORIA_STUDIO_REVISION"),
        configuration_error,
    }
}

async fn read_release(client: &reqwest::Client, server: &Url) -> Result<Release, String> {
    let mut endpoint = server.clone();
    endpoint.set_path("/api/v1/status");
    let response = client
        .get(endpoint)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-store")
        .send()
        .await
        .map_err(|_| {
            format!("Impossibile raggiungere {server}. Verifica l’indirizzo e la connessione.")
        })?;
    if response.status().is_redirection() {
        return Err("Il controllo di stato reindirizza la richiesta. Usa l’indirizzo finale dell’istanza che espone direttamente l’API.".into());
    }
    if !response.status().is_success() {
        return Err(format!(
            "Il server ha risposto con HTTP {} al controllo di stato.",
            response.status().as_u16()
        ));
    }

    let body = read_bytes(response, 16 * 1024)
        .await
        .ok_or(INVALID_STATUS)?;
    parse_release(&body)
}

async fn read_bytes(mut response: reqwest::Response, limit: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > limit {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

fn parse_release(body: &[u8]) -> Result<Release, String> {
    let mut envelope: Map<String, Value> =
        serde_json::from_slice(body).map_err(|_| INVALID_STATUS)?;
    let protocol_version = envelope
        .get("protocolVersion")
        .and_then(Value::as_f64)
        .filter(|number| (1.0..=f64::from(u32::MAX)).contains(number) && number.fract() == 0.0)
        .ok_or(INVALID_STATUS)? as u32;
    if protocol_version != 1 {
        return Err(format!(
            "Il protocollo {protocol_version} non è supportato da questa versione di Studio."
        ));
    }
    let correlation_id = envelope.get("correlationId").and_then(Value::as_str);
    if envelope.contains_key("error") || correlation_id.is_none_or(|id| id.trim().is_empty()) {
        return Err(INVALID_STATUS.into());
    }

    let release = envelope.remove("release").ok_or(INVALID_STATUS)?;
    let release: Release = serde_json::from_value(release).map_err(|_| INVALID_STATUS)?;
    if release.version.trim().is_empty() || release.revision.trim().is_empty() {
        return Err(INVALID_STATUS.into());
    }
    Ok(release)
}

fn save_server(configuration: &std::path::Path, server: &Url) -> io::Result<()> {
    let directory = configuration
        .parent()
        .expect("configuration has a parent directory");
    fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(server.as_str().as_bytes())?;
    file.persist(configuration)?;
    Ok(())
}

#[tauri::command]
async fn connect(
    studio: State<'_, Studio>,
    app: tauri::AppHandle,
    address: String,
) -> Result<Release, String> {
    let server = server_address(&address)?;
    let release = read_release(&studio.client, &server).await?;
    web::verify_page(&studio.client, &server).await?;
    let identity = studio.next_window.fetch_add(1, Ordering::Relaxed);
    let root = server.origin();
    let builder = WebviewWindowBuilder::new(
        &app,
        format!("server-{identity}"),
        WebviewUrl::External(server.clone()),
    )
    .title(format!("Grimoria Studio · {}", root.ascii_serialization()))
    .inner_size(1180.0, 800.0)
    .min_inner_size(640.0, 480.0)
    .on_navigation(move |url| url.origin() == root)
    .on_new_window(|_, _| NewWindowResponse::Deny);
    #[cfg(target_os = "windows")]
    // Wry maps custom protocols to scheme://<protocol>.* on WebView2.
    let builder = builder.use_https_scheme(
        server.scheme() == "http"
            && server
                .host_str()
                .is_some_and(|host| host.starts_with("tauri.") || host.starts_with("ipc.")),
    );
    let window = builder
        .build()
        .map_err(|error| format!("Apertura del client Grimoria non riuscita: {error}"))?;
    if let Err(error) = save_server(&studio.configuration, &server) {
        let _ = window.close();
        return Err(format!("Salvataggio dell’indirizzo non riuscito: {error}"));
    }
    for (label, old_window) in app.webview_windows() {
        if label.starts_with("server-") && label != window.label() {
            let _ = old_window.close();
        }
    }
    Ok(release)
}

#[tauri::command]
fn finish_smoke(studio: State<'_, Studio>, result: serde_json::Value) -> Result<(), String> {
    studio
        .smoke
        .as_ref()
        .ok_or("Verifica non attiva.")?
        .write_result(result)
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![studio_info, connect, finish_smoke])
        .setup(|app| {
            let smoke = Smoke::from_args()?;
            let mut launcher =
                WebviewWindowBuilder::new(app, "launcher", WebviewUrl::App("index.html".into()))
                    .title("Grimoria Studio · Connessione")
                    .inner_size(600.0, 420.0)
                    .min_inner_size(440.0, 380.0)
                    .on_navigation(|url| {
                        matches!(
                            (url.scheme(), url.host_str()),
                            ("tauri", Some("localhost")) | ("http", Some("tauri.localhost"))
                        )
                    })
                    .on_new_window(|_, _| NewWindowResponse::Deny);
            if let Some(smoke) = &smoke {
                launcher = launcher.initialization_script(smoke.script());
            }
            let configuration = match &smoke {
                Some(smoke) => smoke.configuration_path(),
                None => app.path().app_config_dir()?.join("server-url"),
            };
            app.manage(Studio {
                configuration,
                client: reqwest::Client::builder()
                    .timeout(Duration::from_secs(8))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()?,
                next_window: AtomicU64::new(0),
                smoke,
            });
            let launcher = launcher.build()?;
            let handle = app.handle().clone();
            launcher.on_window_event(move |event| {
                if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                    handle.exit(0);
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Impossibile avviare Grimoria Studio");
}

#[cfg(test)]
mod status_tests {
    use super::{INVALID_STATUS, parse_release};

    #[test]
    fn validates_the_status_envelope_before_accepting_a_release() {
        let payload = br#"{"protocolVersion":1,"correlationId":"r123","release":{"version":"0.1.0","revision":"7dacc"}}"#;
        let release = parse_release(payload).unwrap();
        assert_eq!(release.version, "0.1.0");
        assert_eq!(release.revision, "7dacc");
        let invalid = [
            r#"{"protocolVersion":1,"release":{"version":"0.1.0","revision":"7dacc"}}"#,
            r#"{"protocolVersion":0,"correlationId":"r123","release":{"version":"0.1.0","revision":"7dacc"}}"#,
            r#"{"protocolVersion":1,"correlationId":"r123","release":{"version":"0.1.0","revision":"7dacc"},"error":null}"#,
            r#"{"protocolVersion":1,"correlationId":"  ","release":{"version":"0.1.0","revision":"7dacc"}}"#,
        ];
        for payload in invalid {
            assert_eq!(
                parse_release(payload.as_bytes()).err().unwrap(),
                INVALID_STATUS
            );
        }
    }

    #[test]
    fn detects_an_unknown_protocol_before_reading_version_specific_fields() {
        let payload = br#"{"protocolVersion":2,"otherShape":{}}"#;
        assert_eq!(
            parse_release(payload).err().unwrap(),
            "Il protocollo 2 non è supportato da questa versione di Studio."
        );
    }
}
