use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

pub const USAGE: &str = "Usage: mcp-http-bridge-rs [--config FILE] [--listen IP:PORT] \
[--allow CIDR,...] [--token-env NAME] \
--route NAME (--command PROGRAM [--arg VALUE]... | --upstream http://IP:PORT/path) \
[--pool N] [--timeout-ms N] [--route ...]";

pub struct Cidr(IpAddr, u32);

impl Cidr {
    fn parse(text: &str) -> Result<Self, String> {
        let (ip, len) = text.split_once('/').ok_or("missing prefix length")?;
        let ip: IpAddr = ip.parse().map_err(|_| "invalid address")?;
        let len: u32 = len.parse().map_err(|_| "invalid prefix")?;
        if len > if ip.is_ipv4() { 32 } else { 128 } {
            return Err("invalid prefix width".into());
        }
        Ok(Self(ip, len))
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.0, ip.to_canonical()) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                (u32::from(a) ^ u32::from(b)).leading_zeros() >= self.1
            }
            (IpAddr::V6(a), IpAddr::V6(b)) => {
                (u128::from(a) ^ u128::from(b)).leading_zeros() >= self.1
            }
            _ => false,
        }
    }
}

pub struct Config {
    pub listen: SocketAddr,
    pub allow: Vec<Cidr>,
    pub token_env: String,
    pub routes: Vec<Route>,
}

pub struct Route {
    pub name: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub upstream: Option<(SocketAddr, String)>,
    pub pool: usize,
    pub timeout: Duration,
}

fn string(value: &str) -> Result<String, String> {
    let quote = value.chars().next().ok_or("empty string")?;
    if !matches!(quote, '"' | '\'') || value.len() < 2 || !value.ends_with(quote) {
        return Err("expected single-line TOML string".into());
    }
    let inner = &value[1..value.len() - 1];
    if inner.contains(quote) || (quote == '"' && inner.contains('\\')) {
        return Err("unsupported TOML escape".into());
    }
    Ok(inner.to_owned())
}

// The file format is a narrow TOML subset; both interfaces share validation.
fn file_args(text: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut in_route = false;
    let mut keys = std::collections::HashSet::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[routes]]" {
            if in_route && !keys.contains("name") {
                return Err("missing route name".into());
            }
            in_route = true;
            keys.clear();
            continue;
        }
        let (key, val) = line.split_once('=').ok_or("expected key = value")?;
        let (key, val) = (key.trim(), val.trim());
        if !keys.insert(key) {
            return Err("duplicate config key".into());
        }
        if in_route && keys.len() == 1 && key != "name" {
            return Err("put name first in [[routes]]".into());
        }
        let flag = match (in_route, key) {
            (false, "listen" | "token_env" | "allow")
            | (true, "upstream" | "command" | "timeout_ms" | "pool") => key,
            (true, "name") => "route",
            (true, "args") => {
                let list = val
                    .strip_prefix('[')
                    .and_then(|v| v.strip_suffix(']'))
                    .ok_or("expected string array")?;
                if !list.trim().is_empty() {
                    for item in list.split(',') {
                        args.extend(["--arg".into(), string(item.trim())?]);
                    }
                }
                continue;
            }
            _ => return Err(format!("unexpected config key {key}")),
        };
        args.push(format!("--{}", flag.replace('_', "-")));
        args.push(if matches!(key, "timeout_ms" | "pool") {
            val.to_owned()
        } else {
            string(val)?
        });
    }
    if in_route && !keys.contains("name") {
        return Err("missing route name".into());
    }
    Ok(args)
}

impl Config {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut cfg = Config {
            listen: "127.0.0.1:8080".parse().unwrap(),
            allow: vec![Cidr::parse("127.0.0.1/32")?, Cidr::parse("::1/128")?],
            token_env: "BRIDGE_BEARER".into(),
            routes: Vec::new(),
        };
        let mut first = true;
        while let Some(key) = args.next() {
            let value = args.next().ok_or(USAGE)?;
            match key.as_str() {
                "--config" => {
                    let contents = std::fs::read_to_string(value).map_err(|e| e.to_string())?;
                    if !first || args.next().is_some() {
                        return Err("use --config alone".into());
                    }
                    return Self::parse(file_args(&contents)?.into_iter());
                }
                "--listen" => cfg.listen = value.parse().map_err(|_| "invalid listener")?,
                "--token-env" => cfg.token_env = value,
                "--allow" => {
                    cfg.allow = value
                        .split(',')
                        .map(|v| Cidr::parse(v.trim()))
                        .collect::<Result<_, _>>()?
                }
                "--route" => {
                    if value.is_empty()
                        || !value
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                        || matches!(value.as_str(), "health" | "ready")
                        || cfg.routes.iter().any(|r| r.name == value)
                    {
                        return Err("invalid or duplicate route".into());
                    }
                    cfg.routes.push(Route {
                        name: value,
                        command: None,
                        args: vec![],
                        upstream: None,
                        pool: 1,
                        timeout: Duration::from_secs(30),
                    });
                }
                _ => {
                    let r = cfg.routes.last_mut().ok_or(USAGE)?;
                    match key.as_str() {
                        "--command" if !value.is_empty() => r.command = Some(value),
                        "--arg" => r.args.push(value),
                        "--pool" => {
                            r.pool = value
                                .parse()
                                .ok()
                                .filter(|n| (1..=128).contains(n))
                                .ok_or("invalid pool")?
                        }
                        "--timeout-ms" => {
                            r.timeout = Duration::from_millis(
                                value
                                    .parse()
                                    .ok()
                                    .filter(|n| *n > 0)
                                    .ok_or("invalid timeout")?,
                            )
                        }
                        "--upstream" => {
                            let url = value
                                .strip_prefix("http://")
                                .ok_or("expected http://IP:PORT/path")?;
                            let (addr, path) = url.split_once('/').unwrap_or((url, ""));
                            if !path.bytes().all(|b| b.is_ascii_graphic() && b != b'#') {
                                return Err("invalid upstream path".into());
                            }
                            r.upstream = Some((
                                addr.parse().map_err(|_| "invalid upstream")?,
                                format!("/{path}"),
                            ));
                        }
                        _ => return Err(USAGE.into()),
                    }
                }
            }
            first = false;
        }
        if cfg.routes.is_empty()
            || cfg.routes.iter().any(|r| {
                r.command.is_some() == r.upstream.is_some()
                    || (r.upstream.is_some() && !r.args.is_empty())
            })
        {
            return Err("each route needs exactly one command or upstream".into());
        }
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_boundaries_and_families() {
        let net = Cidr::parse("192.0.2.0/25").unwrap();
        assert!(net.contains("192.0.2.127".parse().unwrap()));
        assert!(!net.contains("192.0.2.128".parse().unwrap()));
        assert!(!net.contains("::1".parse().unwrap()));
        assert!(Cidr::parse("::1/129").is_err());
        assert!(
            Cidr::parse("::/0")
                .unwrap()
                .contains("::1".parse().unwrap())
        );
    }

    #[test]
    fn parses_two_routes_and_rejects_unknowns() {
        let args = file_args(include_str!("../example.toml")).unwrap();
        let conf = Config::parse(args.into_iter()).unwrap();
        assert_eq!(conf.routes.len(), 2);
        assert_eq!(conf.routes[0].args, ["serve"]);
        assert!(file_args("allow_all = 1").is_err());
        assert!(file_args("[[routes]]\nname='a'\nname='b'").is_err());
    }
}
