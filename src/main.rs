#![forbid(unsafe_code)]

mod config;
mod http;
mod rpc;

use config::{Config, Route, USAGE};
use http::{Request, reply};
use std::io::{BufReader, Write};
use std::net::{IpAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{env, thread};

struct Pool {
    route: Route,
    slots: Vec<Mutex<Option<rpc::Worker>>>,
}

struct Gateway {
    pools: Vec<Pool>,
    config: Config,
    bearer: String,
}

impl Gateway {
    fn new(mut config: Config, key: &str) -> Result<Self, String> {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("missing or invalid bearer value".into());
        }
        let pools = config
            .routes
            .drain(..)
            .map(|route| {
                let slots = (0..route.pool).map(|_| Mutex::new(None)).collect();
                Pool { route, slots }
            })
            .collect();
        Ok(Self {
            pools,
            config,
            bearer: format!("Bearer {key}"),
        })
    }

    fn dispatch(&self, peer: IpAddr, req: Request, out: &mut impl Write) -> Result<(), u16> {
        if !self.config.allow.iter().any(|net| net.contains(peer))
            || req.headers.contains_key("origin")
        {
            return Err(403);
        }
        let auth = req.headers.get("authorization").ok_or(401u16)?;
        if auth.len() != self.bearer.len()
            || auth
                .bytes()
                .zip(self.bearer.bytes())
                .fold(0, |acc, (x, y)| acc | (x ^ y))
                != 0
        {
            return Err(401);
        }
        if matches!(req.path.as_str(), "health" | "ready") {
            if req.method != "GET" {
                return Err(405);
            }
            let ready = req.path == "health"
                || self
                    .pools
                    .iter()
                    .all(|p| p.slots.iter().any(|s| s.try_lock().is_ok()));
            if !ready {
                return Err(503);
            }
            reply(out, 200, "application/json", "{\"ok\":true}");
            return Ok(());
        }
        let pool = self
            .pools
            .iter()
            .find(|p| p.route.name == req.path)
            .ok_or(404u16)?;
        let mut slot = pool
            .slots
            .iter()
            .find_map(|s| s.try_lock().ok())
            .ok_or(503u16)?;
        if let Some((addr, path)) = &pool.route.upstream {
            return req.proxy(*addr, path, pool.route.timeout, out);
        }
        if req.method != "POST" {
            return Err(405);
        }
        let response = rpc::call(&mut slot, &pool.route, &self.config.token_env, &req.body)?;
        let sse = req
            .headers
            .get("accept")
            .is_some_and(|s| s.contains("text/event-stream"));
        if response.is_empty() {
            reply(out, 202, "application/json", "");
        } else if sse {
            reply(
                out,
                200,
                "text/event-stream",
                &format!("event: message\ndata: {}\n\n", response.trim()),
            );
        } else {
            reply(out, 200, "application/json", response.trim());
        }
        Ok(())
    }
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1).peekable();
    if args
        .peek()
        .is_some_and(|v| matches!(v.as_str(), "--help" | "-h"))
    {
        println!("{USAGE}");
        return Ok(());
    }
    let cfg = Config::parse(args)?;
    let key = env::var(&cfg.token_env).map_err(|_| "missing bearer environment variable")?;
    let addr = cfg.listen;
    let gateway = Arc::new(Gateway::new(cfg, &key)?);
    let server = TcpListener::bind(addr).map_err(|e| e.to_string())?;
    println!("listening {}", server.local_addr().unwrap());
    for conn in server.incoming() {
        let Ok(mut socket) = conn else {
            continue;
        };
        let Ok(peer) = socket.peer_addr() else {
            continue;
        };
        let timeout = Some(Duration::from_secs(10));
        if socket.set_read_timeout(timeout).is_err() || socket.set_write_timeout(timeout).is_err() {
            continue;
        }
        if Arc::strong_count(&gateway) > 128 {
            reply(&mut socket, 503, "text/plain", "");
            continue;
        }
        let gateway = Arc::clone(&gateway);
        thread::spawn(move || {
            let result = Request::read(BufReader::new(&socket))
                .and_then(|req| gateway.dispatch(peer.ip(), req, &mut socket));
            if let Err(code) = result {
                reply(&mut socket, code, "text/plain", "");
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
