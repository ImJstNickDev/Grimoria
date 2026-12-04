use std::{env, error::Error, path::PathBuf};

use axum::Extension;
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{
    application::StatusService,
    http::router,
    platform::catalog::{maintain_import_batches, work_import_batches},
};
use grimoria_storage::{migrate, pool};
use tokio::net::TcpListener;

const USAGE: &str = "Usage: grimoria-server [serve|migrate|setup-token]";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args();
    let command = args.nth(1);
    if args.next().is_some() {
        return Err(USAGE.into());
    }

    match command.as_deref() {
        None | Some("serve") => serve(&database_url()?).await,
        Some("migrate") => {
            migrate(&database_url()?).await?;
            println!("PostgreSQL schema is current");
            Ok(())
        }
        Some("setup-token") => {
            let database = pool(&database_url()?)?;
            match grimoria_server::platform::auth::issue_setup_token(&database).await? {
                Some(token) => println!("{token}"),
                None => return Err("The instance already has an Owner".into()),
            }
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(_) => Err(USAGE.into()),
    }
}

fn database_url() -> Result<String, Box<dyn Error>> {
    let url = env::var("DATABASE_URL").unwrap_or_default();
    if url.trim().is_empty() {
        return Err("DATABASE_URL must be set".into());
    }
    Ok(url)
}

async fn serve(database_url: &str) -> Result<(), Box<dyn Error>> {
    grimoria_server::platform::validate_public_origin()?;
    let bind = env::var("GRIMORIA_BIND").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let web_dir = env::var_os("GRIMORIA_WEB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("apps/web/dist"));
    let release = ReleaseInfo {
        version: option_env!("GRIMORIA_VERSION")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(env!("CARGO_PKG_VERSION"))
            .into(),
        revision: option_env!("GRIMORIA_REVISION")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("dev")
            .into(),
    };
    let db = pool(database_url)?;
    let app = router(StatusService::new(release), db.clone(), &web_dir);
    let (app, media_worker) = match grimoria_server::platform::assets::MediaStore::from_env()? {
        Some(store) => (
            app.layer(Extension(store.clone())),
            Some(tokio::spawn(store.maintain(db.clone()))),
        ),
        None => (app, None),
    };
    let listener = TcpListener::bind(bind).await?;
    println!("Grimoria listening on {}", listener.local_addr()?);
    let maintenance = tokio::spawn(maintain_import_batches(db.clone()));
    let engine_worker = tokio::spawn(grimoria_server::platform::work_engine(db.clone()));
    let playback_worker = tokio::spawn(grimoria_server::platform::work_playback(db.clone()));
    let catalog_worker = tokio::spawn(work_import_batches(db));
    let server = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
    maintenance.abort();
    catalog_worker.abort();
    playback_worker.abort();
    engine_worker.abort();
    if let Some(worker) = media_worker {
        worker.abort();
    }
    server?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("could not listen for Ctrl-C");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("could not listen for SIGTERM")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
