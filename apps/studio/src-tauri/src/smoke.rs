use std::{env, fs, path::PathBuf};

use url::{Host, Url};

use crate::server_address;

pub struct Smoke {
    server: Url,
    result: PathBuf,
}

impl Smoke {
    pub fn from_args() -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let mut args = env::args_os().skip(1);
        if args.next().as_deref() != Some(std::ffi::OsStr::new("--smoke")) {
            return Ok(None);
        }
        let address = args.next().ok_or("Indirizzo smoke mancante.")?;
        let result = args.next().ok_or("File di esito smoke mancante.")?;
        if args.next().is_some() {
            return Err("Uso: grimoria-studio --smoke URL FILE".into());
        }
        let server = server_address(address.to_str().ok_or("Indirizzo smoke non valido.")?)?;
        if server.host() != Some(Host::Ipv4(std::net::Ipv4Addr::LOCALHOST))
            || server.scheme() != "http"
        {
            return Err("La verifica smoke richiede un server HTTP su 127.0.0.1.".into());
        }
        Ok(Some(Self {
            server,
            result: result.into(),
        }))
    }

    pub fn script(&self) -> String {
        let config = serde_json::json!({"server": self.server.as_str()});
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
