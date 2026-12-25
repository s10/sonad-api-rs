use std::net::{Ipv4Addr, SocketAddr};

const INTERNAL_ADDR: &str = "INTERNAL_ADDR";

#[derive(Debug)]
pub struct Config {
    pub internal_addr: SocketAddr,
}

#[derive(Debug, thiserror::Error)]
#[error("{name} is not a valid address: {value:?} (expected something like 127.0.0.1:9083)")]
pub struct InvalidAddress {
    name: &'static str,
    value: String,
}

impl Config {
    pub fn from_env() -> Result<Self, InvalidAddress> {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, InvalidAddress> {
        let internal_addr = match var(INTERNAL_ADDR) {
            Some(value) => value.parse().map_err(|_| InvalidAddress { name: INTERNAL_ADDR, value })?,
            None => (Ipv4Addr::LOCALHOST, 9083).into(),
        };
        Ok(Self { internal_addr })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_address_defaults_to_this_machine_only() {
        let config = Config::from_vars(|_| None).unwrap();

        assert_eq!(config.internal_addr, "127.0.0.1:9083".parse().unwrap());
    }

    #[test]
    fn internal_address_comes_from_its_variable() {
        let config = Config::from_vars(|name| (name == INTERNAL_ADDR).then(|| "0.0.0.0:7000".to_owned())).unwrap();

        assert_eq!(config.internal_addr, "0.0.0.0:7000".parse().unwrap());
    }

    #[test]
    fn a_wrong_address_is_reported_with_its_variable_and_value() {
        let error = Config::from_vars(|_| Some("9083".to_owned())).unwrap_err().to_string();

        assert!(error.contains("INTERNAL_ADDR"), "{error}");
        assert!(error.contains("\"9083\""), "{error}");
    }
}
