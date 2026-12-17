//! The language server's session log, its replay and its fault injection
//! (hidden, self-hosting SH6a0; SH6's design §2.1 4–5): the oracle of klk's
//! server and supervisor.
//!
//! - `KLC_LSP_LOG=FILE` records a session: each message the server is
//!   given, each `publish_dirty` (the end of a batch), each message it
//!   sends, a panic klc caught (`catch_unwind`: an analysis, a request),
//!   the end of the input and the exit. A directory (an existing one, or a
//!   name ending in `/`) takes one log per server, named by the thread
//!   (`cargo test`'s test name), the process and a count: the in-crate
//!   tests' sessions. `KLC_LSP_LOG_MAX` (bytes, default 64 MiB) ends a log
//!   that grows past it with `truncated`.
//! - `klc lsp --replay FILE` gives the server a log's messages, batches and
//!   ends again, on this thread, writing what it sends to stdout, and exits
//!   as the session did: what a live session sent, without its reader
//!   thread's timing.
//! - `KLC_LSP_FAULT=SPEC[,SPEC...]`, SPEC `analysis:N`,
//!   `request:METHOD[:N]` or `write:METHOD[:N]`:
//!   - `analysis:N`: a panic in the Nth *document* analysis (counted from
//!     the server's start: an analysis of an open document whose text or
//!     target changed, made for a publish or a request; not the probes
//!     completion and signature help analyse, which are klc's internals),
//!     inside the analysis' `catch_unwind`, so the document gets "klc's
//!     checker failed";
//!   - `request:METHOD[:N]`: the Nth request of METHOD (default the first)
//!     dies before its handler runs: answered as a request that panics in
//!     `catch_unwind` is (lsp.rs, "klc lsp failed on ...");
//!   - `write:METHOD[:N]`: the Nth request of METHOD dies while its answer
//!     is written: its handler runs (what it analyses is analysed), and
//!     its answer is replaced by the request death's.
//!   - `crash:MARK` (SH6f1's review fix-up): every document analysis of a
//!     text that contains MARK panics, as a checker that really crashes on
//!     a document does (the document gets "klc's checker failed" each time
//!     it is analysed); klk's worker dies in each such analysis, while a
//!     restarted worker restores too, unless the supervisor poisoned it.
//!   - `probe:N` (SH6g): a panic in the Nth probe (counted from the
//!     server's start: an analysis that isn't a document's, made by a
//!     request: completion's and signature help's probes, rename's fresh
//!     analysis, the programs it scans and the edited program, a quick
//!     fix's check), inside the analysis' `catch_unwind`, so the probe is
//!     klc's failed analysis; klk's worker dies in it, and its supervisor
//!     gives the request again with that probe failed.
//!   With the log, a klc panic's transcript is what klk's supervisor must
//!   answer. klk's `KLK_LSP_FAULT` takes the same SPECs (SH6's design
//!   §3.2): `analysis:N` kills the worker in its Nth document analysis,
//!   counted by the supervisor across the worker's restarts (not the
//!   analyses a restarted worker makes again while the log is replayed);
//!   `request:` kills it when the request starts; `write:` kills it after
//!   it has written part of the answer (the header and half the body,
//!   flushed), which the supervisor must drop whole before it answers the
//!   request as klc does.
//!
//! The log's format, one event after another:
//!
//! ```text
//! klc-lsp-log 1
//! name NAME          (the thread's name, a directory's logs)
//! target T           (the server's target, where it isn't the last said:
//!                     before an event; the tests set it directly)
//! > N                (a message given to the server: N bytes of JSON and
//! BODY                a line end)
//! p                  (publish_dirty: the end of a batch)
//! d                  (every document marked changed: the tests' re-ask)
//! < N                (a message the server sent: its body)
//! BODY
//! ! panic            (klc caught a panic in the event before)
//! eof                (the input ended without `exit`)
//! exit C             (the server exits with status C)
//! truncated          (KLC_LSP_LOG_MAX reached; nothing after)
//! ```

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::process::ExitCode;

use crate::json::Json;
use crate::target::Target;

pub struct Log {
    file: std::fs::File,
    written: u64,
    max: u64,
    target: Target,
    done: bool,
}

thread_local! {
    /// A panic klc caught since the last event was logged.
    static PANICKED: Cell<bool> = const { Cell::new(false) };
    /// The faults to inject (`KLC_LSP_FAULT`), and the counts so far:
    /// analyses, and requests by method.
    static FAULTS: RefCell<Option<Faults>> = const { RefCell::new(None) };
    /// A document analysis is under way (`analysis:N` counts these).
    static DOCUMENT: Cell<bool> = const { Cell::new(false) };
    /// A `write:` fault's request is being handled: its method.
    static WRITING: RefCell<Option<String>> = const { RefCell::new(None) };
}

static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Log {
    /// `KLC_LSP_LOG`'s log for a new server, if set.
    pub fn from_env() -> Option<Log> {
        let p = std::env::var_os("KLC_LSP_LOG")?;
        let path = std::path::PathBuf::from(&p);
        let dir = path.is_dir() || p.to_string_lossy().ends_with('/');
        let thread = std::thread::current();
        // (In the tests, a server on an unnamed thread is one of the property
        // and fuzz tests' thousands, on `on_klc_stack`'s threads: not logged
        // to a directory, which takes the named tests' sessions.)
        if dir && cfg!(test) && thread.name().is_none() {
            return None;
        }
        let name = thread.name().unwrap_or("main").replace("::", ".");
        let file_path = if dir {
            let _ = std::fs::create_dir_all(&path);
            let k = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            path.join(format!("{name}.{}.{k}.log", std::process::id()))
        } else {
            path
        };
        let file = std::fs::File::create(&file_path).ok()?;
        let max = std::env::var("KLC_LSP_LOG_MAX").ok().and_then(|m| m.parse().ok()).unwrap_or(64 << 20);
        let mut log = Log { file, written: 0, max, target: Target::X86_64Linux, done: false };
        log.raw(b"klc-lsp-log 1\n");
        if dir {
            log.raw(format!("name {name}\n").as_bytes());
        }
        Some(log)
    }

    fn raw(&mut self, b: &[u8]) {
        if self.done {
            return;
        }
        if self.written + b.len() as u64 > self.max {
            let _ = self.file.write_all(b"truncated\n");
            self.done = true;
            return;
        }
        self.written += b.len() as u64;
        let _ = self.file.write_all(b);
    }

    fn body(&mut self, tag: &str, body: &str) {
        let mut b = format!("{tag} {}\n", body.len()).into_bytes();
        b.extend_from_slice(body.as_bytes());
        b.push(b'\n');
        self.raw(&b);
    }

    /// Before an event: the server's target, if it isn't the last said.
    fn before(&mut self, target: Target) {
        if target != self.target {
            self.target = target;
            self.raw(format!("target {}\n", target.name()).as_bytes());
        }
    }

    /// A message given to the server.
    pub fn message(&mut self, m: &Json, target: Target) {
        self.before(target);
        self.body(">", &m.to_string());
    }

    /// `publish_dirty`, or (`d`) every document marked changed.
    pub fn event(&mut self, e: &str, target: Target) {
        self.before(target);
        self.raw(format!("{e}\n").as_bytes());
    }

    /// The server exits with status `code`.
    pub fn exit(&mut self, code: u8) {
        self.raw(format!("exit {code}\n").as_bytes());
    }

    /// A message the server sent.
    pub fn sent(&mut self, body: &str) {
        self.body("<", body);
    }

    /// After an event: a panic klc caught in it.
    pub fn after(&mut self) {
        if PANICKED.with(|p| p.replace(false)) {
            self.raw(b"! panic\n");
        }
    }
}

/// klc caught a panic (an analysis, a request).
pub fn panicked() {
    PANICKED.with(|p| p.set(true));
}

/// One event of a log.
pub enum Event {
    Target(Target),
    Message(String),
    Publish,
    Dirty,
    Eof,
}

/// The events of a log that a replay gives the server (what it sent, its
/// panics and exit are what the replay makes again).
pub fn read(text: &[u8]) -> Result<Vec<Event>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    let line = |i: &mut usize| -> Option<String> {
        if *i >= text.len() {
            return None;
        }
        let end = text[*i..].iter().position(|&b| b == b'\n').map_or(text.len(), |e| *i + e);
        let l = String::from_utf8_lossy(&text[*i..end]).into_owned();
        *i = end + 1;
        Some(l)
    };
    match line(&mut i) {
        Some(h) if h == "klc-lsp-log 1" => {}
        _ => return Err("not a klc-lsp-log 1 log".into()),
    }
    while let Some(l) = line(&mut i) {
        let (tag, rest) = l.split_once(' ').unwrap_or((l.as_str(), ""));
        match tag {
            ">" | "<" => {
                let n: usize = rest.parse().map_err(|_| format!("a bad length: {l}"))?;
                if i + n > text.len() {
                    return Err("a message runs past the end".into());
                }
                let body = &text[i..i + n];
                i += n + 1;
                if tag == ">" {
                    out.push(Event::Message(String::from_utf8_lossy(body).into_owned()));
                }
            }
            "target" => out.push(Event::Target(Target::from_name(rest).ok_or(format!("unknown target `{rest}`"))?)),
            "p" => out.push(Event::Publish),
            "d" => out.push(Event::Dirty),
            "eof" => out.push(Event::Eof),
            "name" | "!" | "exit" | "truncated" | "" => {}
            _ => return Err(format!("an unknown event: {l}")),
        }
    }
    Ok(out)
}

/// `klc lsp --replay FILE`.
pub fn replay(path: &str) -> ExitCode {
    let text = match std::fs::read(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("klc lsp: can't read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let events = match read(&text) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("klc lsp: {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let mut server = super::Server::new(Box::new(std::io::stdout()));
    for e in events {
        match e {
            Event::Target(t) => server.target = t,
            Event::Message(m) => {
                let Ok(j) = Json::parse(&m) else { continue };
                if let Some(code) = server.handle(&j) {
                    return code;
                }
            }
            Event::Publish => server.publish_dirty(),
            Event::Dirty => server.mark_dirty(),
            Event::Eof => {
                server.eof();
                return ExitCode::from(1);
            }
        }
    }
    ExitCode::SUCCESS
}

/// A fault's kind: `analysis:`, `request:`, `write:`, `crash:`, `probe:`.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Analysis,
    Request,
    Write,
    Crash,
    Probe,
}

struct Faults {
    specs: Vec<(Kind, String, usize)>,
    analyses: usize,
    probes: usize,
    requests: Vec<(String, usize)>,
}

fn faults<R>(f: impl FnOnce(&mut Faults) -> R) -> Option<R> {
    FAULTS.with(|x| {
        let mut x = x.borrow_mut();
        if x.is_none() {
            let spec = std::env::var("KLC_LSP_FAULT").unwrap_or_default();
            let mut specs = Vec::new();
            for s in spec.split(',').filter(|s| !s.is_empty()) {
                let (kind, rest) = s.split_once(':').unwrap_or((s, ""));
                let kind = match kind {
                    "analysis" => {
                        specs.extend(rest.parse().ok().map(|n| (Kind::Analysis, String::new(), n)));
                        continue;
                    }
                    "probe" => {
                        specs.extend(rest.parse().ok().map(|n| (Kind::Probe, String::new(), n)));
                        continue;
                    }
                    "request" => Kind::Request,
                    "write" => Kind::Write,
                    "crash" => {
                        if !rest.is_empty() {
                            specs.push((Kind::Crash, rest.to_string(), 0));
                        }
                        continue;
                    }
                    _ => continue,
                };
                // METHOD[:N] (a method with `:` in it: the last `:N`).
                match rest.rsplit_once(':') {
                    Some((m, n)) if n.parse::<usize>().is_ok() => specs.push((kind, m.to_string(), n.parse().unwrap())),
                    _ => specs.push((kind, rest.to_string(), 1)),
                }
            }
            *x = Some(Faults { specs, analyses: 0, probes: 0, requests: Vec::new() });
        }
        x.as_mut().map(f)
    })
}

/// A document analysis (lsp.rs `with_analysis`) starts or ends.
pub fn document(on: bool) {
    DOCUMENT.with(|d| d.set(on));
}

/// An analysis starts: panic if it is the document analysis or the probe
/// `KLC_LSP_FAULT` names.
pub fn analysis() {
    if !DOCUMENT.with(|d| d.get()) {
        // A probe (`probe:N`, SH6g).
        let hit = faults(|f| {
            f.probes += 1;
            let n = f.probes;
            f.specs.iter().any(|(k, _, m)| *k == Kind::Probe && *m == n).then_some(n)
        })
        .flatten();
        if let Some(n) = hit {
            panic!("KLC_LSP_FAULT: probe {n}");
        }
        return;
    }
    let hit = faults(|f| {
        f.analyses += 1;
        let n = f.analyses;
        f.specs.iter().any(|(k, _, m)| *k == Kind::Analysis && *m == n).then_some(n)
    })
    .flatten();
    if let Some(n) = hit {
        panic!("KLC_LSP_FAULT: analysis {n}");
    }
}

/// A document analysis of `text` is under way: panic if `crash:` names
/// a mark in it.
pub fn crash(text: &str) {
    if !DOCUMENT.with(|d| d.get()) {
        return;
    }
    let hit = faults(|f| f.specs.iter().any(|(k, m, _)| *k == Kind::Crash && text.contains(m.as_str()))).unwrap_or(false);
    if hit {
        panic!("KLC_LSP_FAULT: crash");
    }
}

/// A request of `method` starts: does it die now (`request:`)? A
/// `write:` death is noted, for `written`.
pub fn request(method: &str) -> bool {
    let kind = faults(|f| {
        let n = match f.requests.iter_mut().find(|(m, _)| m == method) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                f.requests.push((method.to_string(), 1));
                1
            }
        };
        f.specs.iter().find(|(k, m, c)| matches!(k, Kind::Request | Kind::Write) && m == method && *c == n).map(|s| s.0)
    })
    .flatten();
    WRITING.with(|w| *w.borrow_mut() = (kind == Some(Kind::Write)).then(|| method.to_string()));
    kind == Some(Kind::Request)
}

/// The answer to a request is written: the method of a `write:` death,
/// whose answer is replaced (once).
pub fn written() -> Option<String> {
    WRITING.with(|w| w.borrow_mut().take())
}
