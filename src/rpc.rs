use crate::config::Route;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;

pub const LIMIT: usize = 1024 * 1024;

// Find the top-level JSON-RPC ID without treating an ID inside params as a reply.
fn id(line: &str) -> Result<Option<&str>, u16> {
    let line = line.trim();
    if !line.starts_with('{') || !line.ends_with('}') {
        return Err(400);
    }
    let mut depth = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut start = 1;
    let mut found = None;
    for (i, ch) in line.char_indices() {
        if quoted {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quoted = false;
            }
            continue;
        }
        if depth == 1 && matches!(ch, ',' | '}') {
            let (key, value) = line[start..i].split_once(':').ok_or(400u16)?;
            let value = value.trim();
            if value.is_empty() {
                return Err(400);
            }
            if key.trim() == "\"id\"" {
                if found.is_some()
                    || !(value.parse::<i64>().is_ok()
                        || (value.starts_with('"') && value.ends_with('"') && value.len() >= 2))
                {
                    return Err(400);
                }
                found = Some(value);
            }
            start = i + 1;
        }
        match ch {
            '"' => quoted = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            _ => (),
        }
        if depth < 0 || (depth == 0 && i + 1 != line.len()) {
            return Err(400);
        }
    }
    if quoted || depth != 0 {
        return Err(400);
    }
    Ok(found)
}

pub struct Worker {
    child: Child,
    send: mpsc::SyncSender<String>,
    recv: mpsc::Receiver<String>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    fn spawn(route: &Route, env_name: &str) -> Result<Self, u16> {
        let mut child = Command::new(route.command.as_ref().unwrap())
            .args(&route.args)
            .env_remove(env_name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| 502u16)?;
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (send, requests) = mpsc::sync_channel::<String>(1);
        let (responses, recv) = mpsc::sync_channel(1);
        thread::spawn(move || {
            for request in requests {
                if writeln!(input, "{request}")
                    .and_then(|()| input.flush())
                    .is_err()
                {
                    break;
                }
                let Ok(expected) = id(&request) else {
                    break;
                };
                let mut line = String::new();
                if expected.is_some() {
                    loop {
                        line.clear();
                        if output
                            .by_ref()
                            .take(LIMIT as u64 + 1)
                            .read_line(&mut line)
                            .is_err()
                            || !line.ends_with('\n')
                            || line.len() > LIMIT
                        {
                            return;
                        }
                        match id(&line) {
                            Ok(None) => continue,
                            Ok(actual) if actual == expected => break,
                            _ => return,
                        }
                    }
                }
                if responses.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Worker { child, send, recv })
    }
}

pub fn call(
    slot: &mut Option<Worker>,
    route: &Route,
    env_name: &str,
    body: &[u8],
) -> Result<String, u16> {
    let text = std::str::from_utf8(body)
        .map_err(|_| 400u16)?
        .replace(['\n', '\r'], " ");
    id(&text)?;
    if slot
        .as_mut()
        .is_some_and(|w| !matches!(w.child.try_wait(), Ok(None)))
    {
        *slot = None;
    }
    if slot.is_none() {
        *slot = Some(Worker::spawn(route, env_name)?);
    }
    let worker = slot.as_ref().unwrap();
    let response = worker.send.send(text).map_err(|_| 502u16).and_then(|()| {
        worker
            .recv
            .recv_timeout(route.timeout)
            .map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => 504,
                mpsc::RecvTimeoutError::Disconnected => 502,
            })
    });
    if response.is_err() {
        *slot = None;
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_nested_ids_and_braces_inside_strings() {
        assert_eq!(
            id(r#"{"params":{"id":5},"id":"}a,","method":"ping"}"#),
            Ok(Some("\"}a,\""))
        );
        assert_eq!(id(r#"{"method":"ping","params":{"id":5}}"#), Ok(None));
        assert!(id(r#"{"id":3,"id":4}"#).is_err());
    }

    #[test]
    fn timeout_discards_worker() {
        let args = [
            "--route",
            "wait",
            "--command",
            "sleep",
            "--arg",
            "3",
            "--timeout-ms",
            "40",
        ];
        let cfg = crate::config::Config::parse(args.into_iter().map(str::to_owned)).unwrap();
        let mut slot = None;
        assert_eq!(
            call(&mut slot, &cfg.routes[0], "TEST_KEY", br#"{"id":1}"#),
            Err(504)
        );
        assert!(slot.is_none());
    }
}
