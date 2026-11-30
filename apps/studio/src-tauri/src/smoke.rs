use std::{env, ffi::OsStr, fs, path::PathBuf};

use url::{Host, Url};

use crate::server_address;

pub struct Smoke {
    server: Url,
    unavailable: Url,
    redirected: Url,
    result: PathBuf,
}

impl Smoke {
    pub fn from_args() -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let mut args = env::args_os().skip(1);
        if args.next().as_deref() != Some(OsStr::new("--smoke")) {
            return Ok(None);
        }
        let args = args.collect::<Vec<_>>();
        let [server, unavailable, redirected, result] = args.as_slice() else {
            return Err(
                "Uso: grimoria-studio --smoke URL URL_SENZA_CLIENT URL_REDIRECT FILE".into(),
            );
        };
        Ok(Some(Self {
            server: loopback_address(server)?,
            unavailable: loopback_address(unavailable)?,
            redirected: loopback_address(redirected)?,
            result: result.into(),
        }))
    }

    pub fn script(&self) -> String {
        let config = serde_json::json!({
            "server": self.server.as_str(),
            "unavailable": self.unavailable.as_str(),
            "redirected": self.redirected.as_str(),
        });
        format!(
            "window.__GRIMORIA_SMOKE__ = {config};\n{}",
            include_str!("../../smoke/launcher.js")
        )
    }

    pub fn configuration_path(&self) -> PathBuf {
        self.result.with_file_name("server-url")
    }

    pub fn write_result(&self, result: serde_json::Value) -> Result<(), String> {
        fs::write(&self.result, result.to_string()).map_err(|error| error.to_string())
    }
}

fn loopback_address(address: &OsStr) -> Result<Url, &'static str> {
    let server = server_address(address.to_str().ok_or("Indirizzo smoke non valido.")?)?;
    if server.host() != Some(Host::Ipv4(std::net::Ipv4Addr::LOCALHOST)) || server.scheme() != "http"
    {
        return Err("La verifica smoke richiede un server HTTP su 127.0.0.1.");
    }
    Ok(server)
}
