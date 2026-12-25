use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::{fs, io};

use axum_client_ip::ClientIpSource;
use secrecy::SecretString;

const DEFAULT_CACHE_FILE: &str = ".local/share/sonad-api-rs/cache.sqlite";

#[derive(Debug)]
pub struct Config {
    pub public_addr: SocketAddr,
    pub internal_addr: SocketAddr,
    pub ekilex_api_key: SecretString,
    pub cache_file: PathBuf,
    cache_file_is_default: bool,
    pub cache_max_mb: u32,
    pub audio_base_url: String,
    pub client_ip_source: ClientIpSource,
    pub unlimited_origins: Vec<String>,
    pub mcp_allowed_hosts: Vec<String>,
    pub mcp_allowed_origins: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{name} is not valid: {value:?} (the default is {default})")]
    Invalid { name: &'static str, value: String, default: &'static str },
}

impl Config {
    pub fn from_env() -> Result<Self, Error> {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    /// The folder of `CACHE_FILE` has to exist, because a mistyped one would start with an empty cache.
    pub fn create_default_cache_folder(&self) -> io::Result<()> {
        match self.cache_file.parent() {
            Some(folder) if self.cache_file_is_default => fs::create_dir_all(folder),
            _ => Ok(()),
        }
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let var = |name: &str| var(name).filter(|value| !value.is_empty());
        let text = |name, default: &str| var(name).unwrap_or_else(|| default.to_owned());
        let chosen_cache_file = var("CACHE_FILE").map(PathBuf::from);
        Ok(Self {
            public_addr: parsed("PUBLIC_ADDR", "127.0.0.1:8083", var)?,
            internal_addr: parsed("INTERNAL_ADDR", "127.0.0.1:9083", var)?,
            ekilex_api_key: var("EKILEX_API_KEY").ok_or(Error::Missing("EKILEX_API_KEY"))?.into(),
            cache_file_is_default: chosen_cache_file.is_none(),
            cache_file: chosen_cache_file.map_or_else(|| default_cache_file(var), Ok)?,
            cache_max_mb: parsed("CACHE_MAX_MB", "2000", var)?,
            audio_base_url: text("AUDIO_BASE_URL", "https://sonaveeb.ee/files/audio/"),
            client_ip_source: parsed("CLIENT_IP_SOURCE", "ConnectInfo", var)?,
            unlimited_origins: list(&text("UNLIMITED_ORIGINS", "")),
            mcp_allowed_hosts: filled_list("MCP_ALLOWED_HOSTS", "localhost,127.0.0.1,::1", var)?,
            mcp_allowed_origins: list(&text("MCP_ALLOWED_ORIGINS", "")),
        })
    }
}

fn default_cache_file(var: impl Fn(&str) -> Option<String>) -> Result<PathBuf, Error> {
    let home = var("HOME").ok_or(Error::Missing("CACHE_FILE"))?;
    Ok(Path::new(&home).join(DEFAULT_CACHE_FILE))
}

fn list(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|item| !item.is_empty()).map(str::to_owned).collect()
}

fn filled_list(
    name: &'static str,
    default: &'static str,
    var: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, Error> {
    let value = var(name).unwrap_or_else(|| default.to_owned());
    let items = list(&value);
    if items.is_empty() { Err(Error::Invalid { name, value, default }) } else { Ok(items) }
}

fn parsed<T: FromStr>(
    name: &'static str,
    default: &'static str,
    var: impl Fn(&str) -> Option<String>,
) -> Result<T, Error> {
    let value = var(name).unwrap_or_else(|| default.to_owned());
    value.parse().map_err(|_| Error::Invalid { name, value, default })
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret;

    use super::*;

    #[test]
    fn only_the_api_key_is_required() {
        let config = config(&[("EKILEX_API_KEY", "secret")]).unwrap();

        assert_eq!(config.ekilex_api_key.expose_secret(), "secret");
        assert_eq!(config.public_addr, "127.0.0.1:8083".parse().unwrap());
        assert_eq!(config.internal_addr, "127.0.0.1:9083".parse().unwrap());
        assert_eq!(config.cache_file, PathBuf::from("/home/me/.local/share/sonad-api-rs/cache.sqlite"));
        assert_eq!(config.cache_max_mb, 2000);
        assert_eq!(config.audio_base_url, "https://sonaveeb.ee/files/audio/");
        assert_eq!(config.client_ip_source, ClientIpSource::ConnectInfo);
        assert_eq!(config.unlimited_origins, Vec::<String>::new());
        assert_eq!(config.mcp_allowed_hosts, ["localhost", "127.0.0.1", "::1"]);
        assert_eq!(config.mcp_allowed_origins, Vec::<String>::new());
    }

    #[test]
    fn every_setting_comes_from_its_variable() {
        let config = config(&[
            ("EKILEX_API_KEY", "secret"),
            ("PUBLIC_ADDR", "0.0.0.0:80"),
            ("INTERNAL_ADDR", "0.0.0.0:81"),
            ("CACHE_FILE", "/data/cache.sqlite"),
            ("CACHE_MAX_MB", "50"),
            ("AUDIO_BASE_URL", "https://audio.example/"),
            ("CLIENT_IP_SOURCE", "XRealIp"),
            ("UNLIMITED_ORIGINS", "https://a.example, http://localhost:3000,"),
            ("MCP_ALLOWED_HOSTS", "api.example,localhost"),
            ("MCP_ALLOWED_ORIGINS", "https://b.example"),
        ])
        .unwrap();

        assert_eq!(config.public_addr, "0.0.0.0:80".parse().unwrap());
        assert_eq!(config.internal_addr, "0.0.0.0:81".parse().unwrap());
        assert_eq!(config.cache_file, PathBuf::from("/data/cache.sqlite"));
        assert_eq!(config.cache_max_mb, 50);
        assert_eq!(config.audio_base_url, "https://audio.example/");
        assert_eq!(config.client_ip_source, ClientIpSource::XRealIp);
        assert_eq!(config.unlimited_origins, ["https://a.example", "http://localhost:3000"]);
        assert_eq!(config.mcp_allowed_hosts, ["api.example", "localhost"]);
        assert_eq!(config.mcp_allowed_origins, ["https://b.example"]);
    }

    #[test]
    fn a_missing_or_empty_key_is_reported() {
        for vars in [&[][..], &[("EKILEX_API_KEY", "")]] {
            let error = config(vars).unwrap_err().to_string();

            assert_eq!(error, "EKILEX_API_KEY is not set");
        }
    }

    #[test]
    fn an_empty_value_means_the_default() {
        let vars = ["PUBLIC_ADDR", "CACHE_FILE", "CACHE_MAX_MB", "AUDIO_BASE_URL"].map(|name| (name, ""));

        let config = config(&[&[("EKILEX_API_KEY", "secret")], &vars[..]].concat()).unwrap();

        assert_eq!(config.public_addr, "127.0.0.1:8083".parse().unwrap());
        assert_eq!(config.cache_file, PathBuf::from("/home/me/.local/share/sonad-api-rs/cache.sqlite"));
        assert_eq!(config.cache_max_mb, 2000);
        assert_eq!(config.audio_base_url, "https://sonaveeb.ee/files/audio/");
    }

    #[test]
    fn a_wrong_value_is_reported_with_its_variable() {
        for name in ["PUBLIC_ADDR", "INTERNAL_ADDR", "CACHE_MAX_MB", "CLIENT_IP_SOURCE"] {
            let error = config(&[("EKILEX_API_KEY", "secret"), (name, "wrong")]).unwrap_err().to_string();

            assert!(error.starts_with(&format!("{name} is not valid: \"wrong\"")), "{error}");
        }
    }

    #[test]
    fn a_host_list_without_a_host_is_reported() {
        let error = config(&[("EKILEX_API_KEY", "secret"), ("MCP_ALLOWED_HOSTS", " ,")]).unwrap_err().to_string();

        assert!(error.starts_with("MCP_ALLOWED_HOSTS is not valid"), "{error}");
    }

    #[test]
    fn without_a_home_folder_the_cache_file_is_required() {
        let error = config(&[("EKILEX_API_KEY", "secret"), ("HOME", "")]).unwrap_err().to_string();

        assert_eq!(error, "CACHE_FILE is not set");
    }

    #[test]
    fn a_chosen_cache_file_needs_no_home_folder() {
        let config =
            config(&[("EKILEX_API_KEY", "secret"), ("HOME", ""), ("CACHE_FILE", "/data/cache.sqlite")]).unwrap();

        assert_eq!(config.cache_file, PathBuf::from("/data/cache.sqlite"));
    }

    #[test]
    fn only_the_default_cache_folder_is_created() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().to_str().unwrap();
        let chosen_file = folder.path().join("mistyped/cache.sqlite");
        let vars = [("EKILEX_API_KEY", "secret"), ("HOME", home)];

        config(&vars).unwrap().create_default_cache_folder().unwrap();
        let chosen = [&vars[..], &[("CACHE_FILE", chosen_file.to_str().unwrap())]].concat();
        config(&chosen).unwrap().create_default_cache_folder().unwrap();

        assert!(folder.path().join(".local/share/sonad-api-rs").is_dir());
        assert!(!folder.path().join("mistyped").exists());
    }

    fn config(vars: &[(&str, &str)]) -> Result<Config, Error> {
        let vars = [vars, &[("HOME", "/home/me")]].concat();
        Config::from_vars(|name| {
            let (_, value) = vars.iter().find(|(var, _)| *var == name)?;
            Some((*value).to_owned())
        })
    }
}
