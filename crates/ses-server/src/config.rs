use std::net::SocketAddr;
use std::path::PathBuf;

/// Server settings, read from the environment.
///
/// - `SES_DATA_DIR`: where the graph database lives (default `./data`)
/// - `SES_KEY_FILE`: the file with the key of an encrypted ledger (ADR 0181).
///   Must be outside `SES_DATA_DIR`. If unset the ledger is plain
/// - `SES_ADDR`: listen address (default `127.0.0.1:8080`)
/// - `SES_ADMIN_EMAIL`: first administrator's email (default `admin@ses.local`)
/// - `SES_ADMIN_PASSWORD`: first administrator's password; if unset a random one is printed once
/// - `SES_COMPANY_NAME`: the name printed on invoices
/// - `SES_COMPANY_ADDRESS`: address lines for invoices, separated by `;`
/// - `SES_AUTH_DISABLED`: development only. Skips sign-in: every request is
///   treated as the first administrator. Only allowed with a loopback `SES_ADDR`.
///   Debug builds default this on for loopback; set `0`/`false`/`no` to require
///   real sign-in. Release builds default it off.
#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    pub key_file: Option<PathBuf>,
    pub addr: SocketAddr,
    pub admin_email: String,
    pub admin_password: Option<String>,
    pub company: crate::Company,
    pub auth_disabled: bool,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let addr_text = get("SES_ADDR").unwrap_or_else(|| "127.0.0.1:8080".into());
        let addr: SocketAddr = addr_text
            .parse()
            .map_err(|e| format!("SES_ADDR '{addr_text}' is not a socket address: {e}"))?;

        let auth_disabled = match get("SES_AUTH_DISABLED").as_deref().map(str::trim) {
            Some("0") | Some("false") | Some("no") => false,
            Some("1") | Some("true") | Some("yes") => true,
            // Debug + loopback: no sign-in friction while developing.
            _ => cfg!(debug_assertions) && addr.ip().is_loopback(),
        };
        if auth_disabled && !addr.ip().is_loopback() {
            return Err(format!(
                "SES_AUTH_DISABLED needs a loopback SES_ADDR such as 127.0.0.1, not {addr}. \
                 Refusing to run with no sign-in on a network."
            ));
        }

        let mut company = crate::Company::default();
        if let Some(name) = get("SES_COMPANY_NAME").filter(|n| !n.trim().is_empty()) {
            company.name = name.trim().to_string();
        }
        if let Some(address) = get("SES_COMPANY_ADDRESS") {
            company.address = address
                .split(';')
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
        }

        Ok(Self {
            data_dir: get("SES_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("data")),
            key_file: get("SES_KEY_FILE").filter(|p| !p.trim().is_empty()).map(PathBuf::from),
            addr,
            admin_email: get("SES_ADMIN_EMAIL").unwrap_or_else(|| "admin@ses.local".into()),
            admin_password: get("SES_ADMIN_PASSWORD").filter(|p| !p.is_empty()),
            company,
            auth_disabled,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides() {
        let d = Config::from_lookup(|_| None).unwrap();
        assert_eq!(d.addr.to_string(), "127.0.0.1:8080");
        assert_eq!(d.data_dir, PathBuf::from("data"));
        assert!(d.admin_password.is_none());
        assert!(d.key_file.is_none());
        // Debug builds skip auth on loopback; release keeps it on.
        assert_eq!(d.auth_disabled, cfg!(debug_assertions));

        let c =
            Config::from_lookup(|k| (k == "SES_ADDR").then(|| "0.0.0.0:9000".to_string())).unwrap();
        assert_eq!(c.addr.port(), 9000);
        assert!(!c.auth_disabled);
        assert!(Config::from_lookup(|k| (k == "SES_ADDR").then(|| "nope".to_string())).is_err());

        let forced_off =
            Config::from_lookup(|k| (k == "SES_AUTH_DISABLED").then(|| "0".to_string())).unwrap();
        assert!(!forced_off.auth_disabled);

        let co = Config::from_lookup(|k| match k {
            "SES_COMPANY_NAME" => Some(" Acme Engineering ".to_string()),
            "SES_COMPANY_ADDRESS" => Some("1 Main St; Springfield, IL 62701;;".to_string()),
            _ => None,
        })
        .unwrap()
        .company;
        assert_eq!(co.name, "Acme Engineering");
        assert_eq!(co.address, ["1 Main St", "Springfield, IL 62701"]);
    }

    #[test]
    fn auth_can_only_be_disabled_on_loopback() {
        let env = |addr: &'static str| {
            move |k: &str| match k {
                "SES_AUTH_DISABLED" => Some("1".to_string()),
                "SES_ADDR" => Some(addr.to_string()),
                _ => None,
            }
        };
        assert!(
            Config::from_lookup(env("127.0.0.1:8080"))
                .unwrap()
                .auth_disabled
        );
        let err = Config::from_lookup(env("0.0.0.0:8080")).unwrap_err();
        assert!(err.contains("loopback"));
    }
}
