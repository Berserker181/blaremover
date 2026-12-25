//! What the Studio plugin talks to: a small web server that only this computer can reach.
//!
//! The plugin can't start programs or read files, but it can send web requests. A check goes like this:
//!
//! 1. `/start` with `{protocol}` answers `{check}`, a name for this check.
//! 2. `/scripts` with `{check, scripts: [{id, name, path, source}], remove: [id]}`, as often as needed, because
//!    Studio limits the size of a request. A script with a known `id` replaces the old one. `remove` can be left out.
//! 3. `/check` with `{check, numbers, items: [{rule, where, ...}]}` answers `{scripts, findings}`. The items are
//!    things that the plugin noticed by itself, such as a spawn. They come back with the words for people, and
//!    with their `object`, `script`, `line`, `code` and `note`, if they have them.
//!    A finding that can be fixed has `edits: [{start, end, old, text, line}]`, in bytes counted from 0.
//! 4. `/fix` with `{check, findings: [id]}` answers `{good: [bool]}`: whether each fix, on its own, solves its
//!    problem without causing another. The plugin is what changes the game, after asking.
//!
//! `/finish` with `{check}` forgets a check, to make room.
//!
//! During a playtest the plugin runs a second time, inside the running game, and can't talk to its other half.
//! So it leaves what it sees here: `/report` with `{game, events}` keeps the events, and `/reports` with `{game}`
//! answers `{events}` and forgets them.
//!
//! `/stop` with `{}` ends the program. A newer version sends it, to take over from an older one.
//!
//! Every request is a POST with JSON. If something is wrong the answer is `{error}`, in words for people.

use std::collections::hash_map::RandomState;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::game::rules::RULES;
use crate::game::{self, Edit, Finding, Place, Script};
use crate::json::{map, Json};

pub const PORT: u16 = 34910;
/// Goes up when the plugin and the program would no longer understand each other.
const PROTOCOL: usize = 3;
/// Proves that a request is from the plugin. A web page can't send it without asking first, and gets a no.
const HEADER: &str = "x-sharp-luau";

/// Studio sends at most 1 MB at a time.
const LARGEST_BODY: usize = 4 << 20;
const LARGEST_HEAD: u64 = 16 << 10;
/// All scripts of one game together. The largest games have around 50 MB.
const LARGEST_GAME: usize = 512 << 20;
/// One for each open game. The one that was used longest ago makes room.
const MOST_CHECKS: usize = 4;
const MOST_CONNECTIONS: usize = 16;
/// From playtests that nobody asked about yet. A script that fails in every frame must not fill the memory.
const MOST_EVENTS: usize = 500;
const PATIENCE: Duration = Duration::from_secs(20);

/// An answer: its status and its JSON.
type Answer = Result<Json, (u16, String)>;

fn refuse<T>(status: u16, why: impl Into<String>) -> Result<T, (u16, String)> {
    Err((status, why.into()))
}

struct Source {
    name: String,
    path: String,
    source: String,
}

/// One game that is being checked.
#[derive(Default)]
struct Check {
    name: String,
    scripts: BTreeMap<usize, Source>,
    size: usize,
    numbers: Vec<String>,
    /// From the last check, for the scripts as they are now.
    findings: Vec<Finding>,
}

impl Check {
    fn scripts(&self) -> Vec<Script<'_>> {
        self.scripts.values().map(|s| Script { name: Some(&s.name), path: Some(&s.path), source: &s.source, ..Script::default() }).collect()
    }

    fn numbers(&self) -> Vec<&str> {
        self.numbers.iter().map(String::as_str).collect()
    }
}

#[derive(Default)]
pub struct Server {
    /// The last used one is at the end.
    checks: Mutex<Vec<Check>>,
    /// What happened in playtests: the game's name and the event.
    events: Mutex<Vec<(String, Json)>>,
    connections: AtomicUsize,
    stopped: AtomicBool,
}

/// Starts to listen, only to programs on this computer.
///
/// Studio only accepts the name "localhost", and Windows tries that as an IPv6 address first. Without an
/// answer there, every request could lose time.
pub fn listen(port: u16) -> std::io::Result<Vec<TcpListener>> {
    let first = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let port = first.local_addr()?.port();
    // Some computers have no IPv6.
    let second = TcpListener::bind((IpAddr::V6(Ipv6Addr::LOCALHOST), port));
    Ok(std::iter::once(first).chain(second).collect())
}

/// Asks the program that already runs to stop, if there is one, and then starts to listen.
///
/// # Errors
/// If the port stays in use, by another program or by a version that doesn't know how to stop.
pub fn take_over(port: u16) -> std::io::Result<Vec<TcpListener>> {
    let ask = || -> std::io::Result<()> {
        let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(1))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        write!(
            stream,
            "POST /stop HTTP/1.1\r\nHost: localhost:{port}\r\n{HEADER}: 1\r\nContent-Length: 2\r\n\r\n{{}}"
        )?;
        std::io::copy(&mut stream, &mut std::io::sink())?;
        Ok(())
    };
    // Usually nothing runs yet, and then there is nobody to answer.
    let _ = ask();
    let mut tries = 0;
    loop {
        match listen(port) {
            Err(error) if error.kind() == ErrorKind::AddrInUse && tries < 30 => tries += 1,
            result => return result,
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

impl Server {
    /// Answers requests until one asks to stop. `tell` gets a line for people after each check.
    pub fn run(&self, listeners: &[TcpListener], tell: impl Fn(&str) + Sync) {
        std::thread::scope(|scope| {
            for listener in listeners {
                scope.spawn(|| self.accept(listener, &tell));
            }
        });
    }

    fn accept(&self, listener: &TcpListener, tell: &(impl Fn(&str) + Sync)) {
        let port = listener.local_addr().map_or(PORT, |address| address.port());
        std::thread::scope(|scope| {
            for stream in listener.incoming() {
                if self.stopped.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else {
                    // For example too many open files, which passes.
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                if self.connections.fetch_add(1, Ordering::Relaxed) >= MOST_CONNECTIONS {
                    self.connections.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let serve = move || {
                    // Also counts down if the check fails in a way that nobody thought of.
                    let _open = Open(&self.connections);
                    // If the plugin has gone away there is nobody to tell.
                    let _ = self.connection(&stream, port, tell);
                    if self.stopped.load(Ordering::Relaxed) {
                        // They wait for a connection before they look whether they should stop.
                        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
                        let _ = TcpStream::connect((Ipv6Addr::LOCALHOST, port));
                    }
                };
                let thread = std::thread::Builder::new().stack_size(game::STACK);
                if thread.spawn_scoped(scope, serve).is_err() {
                    self.connections.fetch_sub(1, Ordering::Relaxed);
                }
            }
        });
    }

    fn connection(&self, stream: &TcpStream, port: u16, tell: &(impl Fn(&str) + Sync)) -> std::io::Result<()> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let request = read_request(stream, port)?;
        let answer = request.and_then(|(path, body)| {
            // A mistake in this program must not leave the plugin waiting.
            let answer = std::panic::AssertUnwindSafe(|| self.answer(&path, &body, tell));
            std::panic::catch_unwind(answer)
                .unwrap_or_else(|_| refuse(500, "The checker program made a mistake, so nothing was checked."))
        });
        let (status, body) = match answer {
            Ok(body) => (200, body),
            Err((status, why)) => (status, map([("error", why.as_str().into())])),
        };
        let body = body.to_string();
        let mut stream = stream;
        write!(
            stream,
            "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            if status == 200 { "OK" } else { "Refused" },
            body.len()
        )?;
        stream.write_all(body.as_bytes())?;
        stream.shutdown(std::net::Shutdown::Write)?;
        // Closing with unread input would throw the answer away, for example when the request was too large.
        let mut rest = stream.take(LARGEST_BODY as u64);
        std::io::copy(&mut rest, &mut std::io::sink())?;
        Ok(())
    }

    /// Answers one request.
    pub fn answer(&self, path: &str, body: &str, tell: impl Fn(&str)) -> Answer {
        let body = Json::parse(body).or_else(|why| refuse(400, format!("The request isn't JSON: {why}")))?;
        if path == "/stop" {
            self.stopped.store(true, Ordering::Relaxed);
            return Ok(map([]));
        }
        if path == "/report" || path == "/reports" {
            return self.events(path == "/report", &body);
        }
        // One at a time: a check already uses the whole computer.
        let mut checks = self.checks.lock().unwrap_or_else(PoisonError::into_inner);
        if path == "/start" {
            if body.get("protocol").and_then(Json::index) != Some(PROTOCOL) {
                return refuse(400, "The plugin and the checker program don't fit together. Download both again.");
            }
            if checks.len() >= MOST_CHECKS {
                checks.remove(0);
            }
            // Hard to guess, and never the same after the program was started again.
            let name = format!("{:016x}", RandomState::new().build_hasher().finish());
            checks.push(Check { name: name.clone(), ..Check::default() });
            return Ok(map([("check", name.as_str().into())]));
        }
        if !["/scripts", "/check", "/fix", "/finish"].contains(&path) {
            return refuse(404, "The checker program doesn't know this request.");
        }
        let name = body.get("check").and_then(Json::text);
        let Some(position) = checks.iter().position(|check| Some(check.name.as_str()) == name) else {
            return refuse(410, "The checker program was restarted. Check your game again.");
        };
        if path == "/finish" {
            checks.remove(position);
            return Ok(map([]));
        }
        // Move it to the end, as the last used one.
        checks[position..].rotate_left(1);
        let check = checks.last_mut().expect("it was just found");
        match path {
            "/scripts" => add_scripts(check, &body),
            "/check" => check_game(check, &body, tell),
            _ => check_fixes(check, &body),
        }
    }

    /// Keeps the events of a playtest, or hands them over.
    fn events(&self, keep: bool, body: &Json) -> Answer {
        let Some(game) = body.get("game").and_then(Json::text) else { return refuse(400, MISSING) };
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        if keep {
            let Some(new) = body.get("events").and_then(Json::list) else { return refuse(400, MISSING) };
            events.extend(new.iter().map(|event| (game.to_owned(), event.clone())));
            let extra = events.len().saturating_sub(MOST_EVENTS);
            events.drain(..extra);
            return Ok(map([]));
        }
        let (mine, others) = std::mem::take(&mut *events).into_iter().partition(|(name, _)| name == game);
        *events = others;
        let mine: Vec<(String, Json)> = mine;
        Ok(map([("events", Json::List(mine.into_iter().map(|(_, event)| event).collect()))]))
    }
}

struct Open<'a>(&'a AtomicUsize);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

const MISSING: &str = "A part of the request is missing or wrong.";

fn add_scripts(check: &mut Check, body: &Json) -> Answer {
    let read = |script: &Json| {
        let text = |name| script.get(name).and_then(Json::text).map(str::to_owned);
        let id = script.get("id")?.index()?;
        Some((id, Source { name: text("name")?, path: text("path")?, source: text("source")? }))
    };
    let scripts = body.get("scripts").and_then(Json::list).and_then(|list| list.iter().map(read).collect());
    let Some::<Vec<_>>(scripts) = scripts else { return refuse(400, MISSING) };
    let gone: Option<Vec<usize>> = match body.get("remove") {
        Some(ids) => ids.list().and_then(|ids| ids.iter().map(Json::index).collect()),
        None => Some(Vec::new()),
    };
    let Some(gone) = gone else { return refuse(400, MISSING) };
    // They are about the old scripts.
    check.findings.clear();
    for id in gone {
        if let Some(old) = check.scripts.remove(&id) {
            check.size -= old.source.len();
        }
    }
    for (id, script) in scripts {
        check.size += script.source.len();
        if let Some(old) = check.scripts.insert(id, script) {
            check.size -= old.source.len();
        }
    }
    if check.size > LARGEST_GAME {
        *check = Check { name: std::mem::take(&mut check.name), ..Check::default() };
        return refuse(413, "This game has more code than the checker program can hold.");
    }
    Ok(map([("scripts", check.scripts.len().into())]))
}

fn check_game(check: &mut Check, body: &Json, tell: impl Fn(&str)) -> Answer {
    let started = Instant::now();
    let list = |name| body.get(name).and_then(Json::list);
    let (Some(numbers), Some(items)) = (list("numbers"), list("items")) else { return refuse(400, MISSING) };
    let numbers: Option<Vec<_>> = numbers.iter().map(|name| name.text().map(str::to_owned)).collect();
    let items: Option<Vec<Json>> = items.iter().map(item).collect();
    let (Some(numbers), Some(items)) = (numbers, items) else { return refuse(400, MISSING) };
    check.numbers = numbers;
    check.findings = game::check(&check.scripts(), &check.numbers());
    let ids: Vec<usize> = check.scripts.keys().copied().collect();
    let paths: Vec<&str> = check.scripts.values().map(|script| script.path.as_str()).collect();
    let place = |place: &Place| {
        vec![
            ("script".to_owned(), ids[place.script].into()),
            ("where".to_owned(), paths[place.script].into()),
            ("line".to_owned(), (place.line as usize).into()),
            ("code".to_owned(), place.code.as_str().into()),
        ]
    };
    let mut findings = Vec::with_capacity(check.findings.len() + items.len());
    for (index, finding) in check.findings.iter().enumerate() {
        let mut entry = place(&finding.place);
        let mut add = |name: &str, value: Json| entry.push((name.to_owned(), value));
        add("id", (index + 1).into());
        add("rule", finding.rule.name.into());
        add("label", finding.rule.label.name().into());
        add("title", finding.rule.title.into());
        add("why", finding.why.as_str().into());
        add("todo", finding.todo.as_str().into());
        if let Some(note) = &finding.note {
            add("note", note.as_str().into());
        }
        if !finding.path.is_empty() {
            add("path", Json::List(finding.path.iter().map(|step| Json::Map(place(step))).collect()));
        }
        if !finding.edits.is_empty() {
            let edit = |edit: &Edit| {
                map([
                    ("start", edit.start.into()),
                    ("end", edit.end.into()),
                    ("old", edit.old.as_str().into()),
                    ("text", edit.text.as_str().into()),
                    ("line", (edit.line as usize).into()),
                ])
            };
            add("edits", Json::List(finding.edits.iter().map(edit).collect()));
        }
        findings.push(Json::Map(entry));
    }
    findings.extend(items);
    let plural = |count: usize, what: &str| format!("{count} {what}{}", if count == 1 { "" } else { "s" });
    let (scripts, problems) = (plural(ids.len(), "script"), plural(findings.len(), "problem"));
    tell(&format!("Checked {scripts} in {:.1} seconds: {problems}.", started.elapsed().as_secs_f32()));
    Ok(map([("scripts", ids.len().into()), ("findings", Json::List(findings))]))
}

/// A finding about something that isn't a line in a script.
fn item(item: &Json) -> Option<Json> {
    let name = item.get("rule")?.text()?;
    let rule = RULES.iter().find(|rule| rule.name == name)?;
    let known = map([
        ("where", item.get("where")?.text()?.into()),
        ("rule", rule.name.into()),
        ("label", rule.label.name().into()),
        ("title", rule.title.into()),
        ("why", rule.why.into()),
        ("todo", rule.todo.into()),
    ]);
    let Json::Map(mut entries) = known else { return None };
    for name in ["object", "script", "line", "code", "note"] {
        if let Some(value) = item.get(name) {
            entries.push((name.to_owned(), value.clone()));
        }
    }
    Some(Json::Map(entries))
}

fn check_fixes(check: &Check, body: &Json) -> Answer {
    let find = |id: &Json| check.findings.get(id.index()?.checked_sub(1)?);
    let findings = body.get("findings").and_then(Json::list).and_then(|ids| ids.iter().map(find).collect());
    let Some::<Vec<&Finding>>(findings) = findings else {
        return refuse(400, "The game was checked again since. Look for the problem in the new list.");
    };
    let good = game::check_fixes(&check.scripts(), &check.numbers(), &findings);
    Ok(map([("good", Json::List(good.into_iter().map(Json::Bool).collect()))]))
}

/// Reads a request: its path and its body, or why it is refused.
#[allow(clippy::type_complexity)]
fn read_request(stream: &TcpStream, port: u16) -> std::io::Result<Result<(String, String), (u16, String)>> {
    let mut reader = BufReader::new(stream);
    let mut head = (&mut reader).take(LARGEST_HEAD);
    let mut line = || {
        let mut line = Vec::new();
        head.read_until(b'\n', &mut line)?;
        match line.pop() {
            Some(b'\n') => Ok(String::from_utf8_lossy(&line).trim_end().to_owned()),
            // Cut off, or longer than anything the plugin sends.
            _ => Err(std::io::Error::from(ErrorKind::InvalidData)),
        }
    };
    let first = line()?;
    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        let line = line()?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let header = |name: &str| headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
    // A web page that is open in a browser on this computer must not get in. It would send an origin, and
    // can't add our header. The host shows if its own address was pointed at this computer.
    let host = header("host").unwrap_or_default();
    let is_here = [format!("127.0.0.1:{port}"), format!("localhost:{port}")].iter().any(|here| here == host);
    if !is_here || header("origin").is_some() || header(HEADER).is_none() {
        return Ok(refuse(403, "Only the Studio plugin can use this."));
    }
    let mut parts = first.split(' ');
    let (method, path) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    if method != "POST" {
        return Ok(refuse(405, "Only POST requests are answered."));
    }
    let Some(length) = header("content-length").and_then(|length| length.parse::<usize>().ok()) else {
        return Ok(refuse(411, "The length of the request is missing."));
    };
    if length > LARGEST_BODY {
        return Ok(refuse(413, "The request is too large."));
    }
    if header("expect").is_some_and(|value| value.eq_ignore_ascii_case("100-continue")) {
        let mut stream = stream;
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(match String::from_utf8(body) {
        Ok(body) => Ok((path.to_owned(), body)),
        Err(_) => refuse(400, "The request isn't valid text."),
    })
}
