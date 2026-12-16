//! Talks to the local Tailscale daemon through its CLI.
//!
//! The CLI is the stable, documented interface on every OS (the LocalAPI transport differs
//! per platform), and every call here is rare: status every few seconds at most, whois once
//! per new connection (cached), cert once a day.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

/// Tailscale 1.104.4 fixes the October 2026 "Tailworm" issues. Older versions get a warning.
pub const MIN_SAFE_VERSION: Version = Version(1, 104, 4);

const CALL_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum TsError {
    #[error("Tailscale is not installed (could not find the tailscale command)")]
    NotInstalled,
    #[error("Tailscale is not connected ({0}). Open Tailscale and log in.")]
    NotRunning(String),
    #[error("tailscale {cmd} failed: {msg}")]
    Command { cmd: String, msg: String },
    #[error("tailscale {0} timed out")]
    Timeout(String),
    #[error("unexpected output from tailscale {cmd}: {msg}")]
    Parse { cmd: String, msg: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Parses "1.106.5-t051131ddb-g8132bfeb0" or "1.104.4".
    pub fn parse(s: &str) -> Option<Self> {
        let core = s.trim().split(['-', ' ', '+']).next()?;
        let mut it = core.split('.').map(|p| p.parse::<u32>().ok());
        Some(Self(it.next()??, it.next()??, it.next().flatten().unwrap_or(0)))
    }

    pub fn is_safe(self) -> bool {
        self >= MIN_SAFE_VERSION
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// What the PC app needs to know about this machine on the tailnet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfStatus {
    pub version: String,
    pub version_ok: bool,
    pub backend_state: String,
    /// e.g. "my-pc.tailnet-name.ts.net" (no trailing dot).
    pub dns_name: String,
    pub ips: Vec<IpAddr>,
    /// True when the tailnet has HTTPS certificates enabled for this machine.
    pub https_enabled: bool,
}

impl SelfStatus {
    pub fn ipv4(&self) -> Option<IpAddr> {
        self.ips.iter().copied().find(IpAddr::is_ipv4)
    }
}

/// Who is on the other end of a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerIdentity {
    /// Tailscale's stable node id: survives IP changes and re-logins.
    pub node_id: String,
    /// Device name, e.g. "pixel-8".
    pub name: String,
    pub os: String,
    pub user: String,
}

/// True for addresses Tailscale hands out (100.64.0.0/10 and fd7a:115c:a1e0::/48).
pub fn is_tailscale_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 100 && (64..=127).contains(&o[1])
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0
        }
    }
}

/// Finds the `tailscale` CLI.
pub fn find_cli() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "tailscale.exe" } else { "tailscale" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(pf) = std::env::var_os(var) {
                candidates.push(Path::new(&pf).join("Tailscale").join(exe));
            }
        }
    } else {
        candidates.push("/Applications/Tailscale.app/Contents/MacOS/Tailscale".into());
        candidates.push("/usr/bin/tailscale".into());
        candidates.push("/usr/local/bin/tailscale".into());
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[derive(Debug, Clone)]
pub struct Tailscale {
    cli: PathBuf,
}

impl Tailscale {
    pub fn locate() -> Result<Self, TsError> {
        find_cli().map(|cli| Self { cli }).ok_or(TsError::NotInstalled)
    }

    async fn run(&self, args: &[&str]) -> Result<String, TsError> {
        let name = args.first().copied().unwrap_or_default().to_owned();
        let mut cmd = Command::new(&self.cli);
        cmd.args(args).kill_on_drop(true);
        #[cfg(windows)]
        {
            // Never flash a console window from the tray app.
            cmd.creation_flags(0x0800_0000);
        }
        let out = tokio::time::timeout(CALL_TIMEOUT, cmd.output())
            .await
            .map_err(|_| TsError::Timeout(name.clone()))?
            .map_err(|e| TsError::Command { cmd: name.clone(), msg: e.to_string() })?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(TsError::Command { cmd: name, msg });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub async fn status(&self) -> Result<SelfStatus, TsError> {
        let text = self.run(&["status", "--json", "--peers=false"]).await?;
        parse_status(&text)
    }

    pub async fn whois(&self, ip: IpAddr) -> Result<PeerIdentity, TsError> {
        let text = self.run(&["whois", "--json", &ip.to_string()]).await?;
        parse_whois(&text)
    }

    /// Fetches (or renews) the Let's Encrypt certificate for this machine's ts.net name.
    pub async fn cert(&self, domain: &str, cert: &Path, key: &Path) -> Result<(), TsError> {
        let cert_s = cert.to_string_lossy();
        let key_s = key.to_string_lossy();
        self.run(&["cert", "--cert-file", &cert_s, "--key-file", &key_s, domain]).await?;
        Ok(())
    }
}

fn parse_err(cmd: &str, msg: impl ToString) -> TsError {
    TsError::Parse { cmd: cmd.into(), msg: msg.to_string() }
}

pub fn parse_status(text: &str) -> Result<SelfStatus, TsError> {
    let v: Value = serde_json::from_str(text).map_err(|e| parse_err("status", e))?;
    let backend = v["BackendState"].as_str().unwrap_or("Unknown").to_owned();
    if backend != "Running" {
        return Err(TsError::NotRunning(backend));
    }
    let me = &v["Self"];
    let dns_name = me["DNSName"].as_str().unwrap_or_default().trim_end_matches('.').to_owned();
    if dns_name.is_empty() {
        return Err(parse_err("status", "this machine has no DNS name (is MagicDNS on?)"));
    }
    let ips = me["TailscaleIPs"]
        .as_array()
        .map(|a| a.iter().filter_map(|ip| ip.as_str()?.parse().ok()).collect())
        .unwrap_or_default();
    let version = v["Version"].as_str().unwrap_or_default().to_owned();
    let version_ok = Version::parse(&version).is_some_and(Version::is_safe);
    let https_enabled =
        v["CertDomains"].as_array().is_some_and(|d| d.iter().any(|x| x.as_str() == Some(dns_name.as_str())));
    Ok(SelfStatus { version, version_ok, backend_state: backend, dns_name, ips, https_enabled })
}

pub fn parse_whois(text: &str) -> Result<PeerIdentity, TsError> {
    let v: Value = serde_json::from_str(text).map_err(|e| parse_err("whois", e))?;
    let node = &v["Node"];
    let node_id = node["StableID"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| parse_err("whois", "missing Node.StableID"))?
        .to_owned();
    let name = node["ComputedName"]
        .as_str()
        .or_else(|| node["Hostinfo"]["Hostname"].as_str())
        .or_else(|| node["Name"].as_str().and_then(|n| n.split('.').next()))
        .unwrap_or("device")
        .to_owned();
    Ok(PeerIdentity {
        node_id,
        name,
        os: node["Hostinfo"]["OS"].as_str().unwrap_or_default().to_owned(),
        user: v["UserProfile"]["LoginName"].as_str().unwrap_or_default().to_owned(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_against_the_tailworm_fix() {
        assert_eq!(Version::parse("1.106.5-t051131ddb-g8132bfeb0"), Some(Version(1, 106, 5)));
        assert!(Version(1, 104, 4).is_safe());
        assert!(!Version::parse("1.104.3").unwrap().is_safe());
        assert!(!Version::parse("1.90.0").unwrap().is_safe());
        assert!(Version::parse("2.0").unwrap().is_safe());
        assert_eq!(Version::parse("garbage"), None);
    }

    #[test]
    fn recognises_tailscale_addresses() {
        assert!(is_tailscale_ip("100.76.12.27".parse().unwrap()));
        assert!(is_tailscale_ip("fd7a:115c:a1e0::1".parse().unwrap()));
        assert!(!is_tailscale_ip("100.128.0.1".parse().unwrap()));
        assert!(!is_tailscale_ip("192.168.1.10".parse().unwrap()));
        assert!(!is_tailscale_ip("127.0.0.1".parse().unwrap()));
    }

    #[test]
    fn parses_status() {
        let s = parse_status(
            r#"{"Version":"1.106.5-tabc","BackendState":"Running","CertDomains":["pc.example.ts.net"],
                "Self":{"DNSName":"pc.example.ts.net.","TailscaleIPs":["100.70.1.2","fd7a:115c:a1e0::2"]}}"#,
        )
        .unwrap();
        assert_eq!(s.dns_name, "pc.example.ts.net");
        assert!(s.version_ok && s.https_enabled);
        assert_eq!(s.ipv4(), Some("100.70.1.2".parse().unwrap()));
        let e = parse_status(r#"{"BackendState":"Stopped","Self":{}}"#).unwrap_err();
        assert!(matches!(e, TsError::NotRunning(_)));
    }

    #[test]
    fn parses_whois() {
        let p = parse_whois(
            r#"{"Node":{"StableID":"nABC","Name":"pixel-8.example.ts.net.","ComputedName":"pixel-8",
                "Hostinfo":{"OS":"android","Hostname":"Pixel 8"}},"UserProfile":{"LoginName":"me@example.com"}}"#,
        )
        .unwrap();
        assert_eq!(p.node_id, "nABC");
        assert_eq!(p.name, "pixel-8");
        assert_eq!(p.os, "android");
        assert!(parse_whois(r#"{"Node":{}}"#).is_err());
    }
}
