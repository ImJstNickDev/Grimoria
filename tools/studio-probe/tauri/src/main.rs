use std::{env, io, path::PathBuf};
use tauri::{webview::NewWindowResponse, WebviewUrl, WebviewWindowBuilder};

fn configuration_error(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url: tauri::Url = env::var("GRIMORIA_PROBE_URL")?.parse()?;
    if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") || url.port().is_none() {
        return Err(
            configuration_error("Expected a loopback probe URL with an explicit port").into(),
        );
    }
    let profile = PathBuf::from(
        env::var_os("GRIMORIA_PROBE_PROFILE")
            .ok_or_else(|| configuration_error("GRIMORIA_PROBE_PROFILE is required"))?,
    );
    let version = tauri::webview_version().unwrap_or_else(|error| error.to_string());
    let physical = env::var("GRIMORIA_PROBE_MODE").as_deref() == Ok("physical");
    let mut overlay_url = url.clone();
    overlay_url.set_path("/overlay.html");
    let overlay_marker = overlay_url.clone();
    let main_origin = url.origin();
    tauri::Builder::default()
        .setup(move |app| {
            let overlay = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::External(overlay_url.clone()))
                .title("Grimoria Studio Probe · Overlay")
                .data_directory(profile.join("overlay"))
                .inner_size(640.0, 360.0)
                .visible(physical)
                .on_navigation(move |url| url == &overlay_marker)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            let monitors = overlay.available_monitors().unwrap_or_default();
            let primary = overlay.primary_monitor().ok().flatten();
            let secondary = monitors.iter().find(|monitor| {
                primary.as_ref().is_some_and(|main| monitor.position() != main.position())
            });
            let secondary_position_requested = physical && secondary.is_some_and(|monitor| {
                overlay.set_position(*monitor.position()).is_ok()
            });
            let displays: Vec<_> = monitors.iter().map(|monitor| {
                serde_json::json!({"width": monitor.size().width, "height": monitor.size().height, "scale": monitor.scale_factor()})
            }).collect();
            let metadata = serde_json::json!({"shell": "tauri", "tauri": tauri::VERSION, "webview": version,
                "displays": displays, "secondaryDisplayRequested": secondary_position_requested});
            WebviewWindowBuilder::new(app, "probe", WebviewUrl::External(url.clone()))
                .title("Grimoria Studio Probe")
                .data_directory(profile.join("main"))
                .inner_size(1000.0, 720.0)
                .initialization_script(format!("globalThis.studioProbeRuntime = {metadata};"))
                .on_navigation(move |url| url.origin() == main_origin)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
