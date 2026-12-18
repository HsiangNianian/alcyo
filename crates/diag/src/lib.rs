//! Diagnostics for testing on real devices (#360): what went on, kept on disk, and a meeting's diagnostic bundle.
//!
//! Two records are kept in the data folder's `logs`, a file of each a day, at most [`KEEP_DAYS`] days and
//! [`MAX_BYTES`] together ([`writer`]):
//!
//! - the app log, `app-YYYYMMDD.log`: everything the app writes to its error output (`eprintln!`), each line with
//!   when it was written ([`capture_stderr`]), and what [`line`] is given;
//! - events, `events-YYYYMMDD.jsonl`: one JSON object a line, with when on the wall clock (`t`, Unix milliseconds)
//!   and since the app started (`mono`, seconds), the meeting it belongs to, and what happened ([`event`]). The
//!   model's start, stop and requests, what was heard and by whom, the board's consolidations, memory.
//!
//! Work asked for one meeting (a turn, a summary, a consolidation, a redraw, a command, with every try of each) is
//! put down to that meeting however late it ends, by the [`Owner`] it was given when asked, never to the one open
//! when it ends. Its events are marked `owned` only while no other meeting has been opened since; a bundle keeps
//! what the model was told and said only from those ([`bundle`]).
//!
//! Recording never waits: a full queue drops what does not fit rather than hold up the window or the audio, and
//! everything is written by a thread of its own.
//!
//! [`bundle`] puts one meeting's share of both together with the meeting, its sound, its boards, the settings (with
//! secrets taken out, [`redact`]) and what the device is ([`device`]) into one `.zip`; [`read`] reads one back for
//! `alcyo-tools diag`.

pub mod bundle;
pub mod device;
pub mod read;
pub mod redact;
mod writer;

pub use writer::{capture_stderr, current_dir, flush, init, line, logs_dir, prune, KEEP_DAYS, MAX_BYTES};

use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The meeting open now, which an event of no [`Owner`] is put down to, and how many times another was opened.
static MEETING: Mutex<(Option<String>, u64)> = Mutex::new((None, 0));
/// Whether the app is listening, when memory is looked at every [`SAMPLE_EVERY`].
static LISTENING: AtomicBool = AtomicBool::new(false);
/// How much more memory the app may use, where the system says (the iPad's `os_proc_available_memory`).
static PROBE: OnceLock<fn() -> Option<u64>> = OnceLock::new();

/// How often memory is noted while listening.
pub const SAMPLE_EVERY: Duration = Duration::from_secs(30);

/// What one model request may keep of its prompt and of its reply, in characters: enough to read what was asked,
/// without a long meeting's events filling the log.
pub const KEEP_CHARS: usize = 48_000;

/// When the app started, as near as can be told: the first time anything here was asked.
pub fn started() -> Instant {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    *STARTED.get_or_init(Instant::now)
}

/// Now on the wall clock, in Unix milliseconds.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// Put what happens from now on down to meeting `id`, or to none.
pub fn set_meeting(id: Option<&str>) {
    let mut meeting = MEETING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if meeting.0.as_deref() != id {
        meeting.0 = id.map(str::to_string);
        meeting.1 += 1;
        drop(meeting);
        event("app.meeting", json!({ "open": id }));
    }
}

/// The meeting events are put down to now.
pub fn meeting() -> Option<String> {
    MEETING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).0.clone()
}

/// The meeting some work was asked for, and which opening of a meeting it was asked after. What the work notes on its
/// thread ([`Owner::enter`]) is put down to that meeting, and is `owned` while it is still the one open and none has
/// been opened since: only then is it known whose words a request carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owner {
    meeting: Option<String>,
    opened: u64,
}

thread_local! {
    static OWNER: RefCell<Option<Owner>> = const { RefCell::new(None) };
}

impl Owner {
    /// The meeting open now.
    pub fn now() -> Self {
        let open = MEETING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Self { meeting: open.0.clone(), opened: open.1 }
    }

    /// Meeting `id`, asked for now: owned only while it is the one open, and no other was opened since.
    pub fn of(id: &str) -> Self {
        Self { meeting: Some(id.to_string()), opened: MEETING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1 }
    }

    /// This thread's owner, for work it hands on to another; none known, nobody's.
    pub fn here() -> Self {
        OWNER.with(|o| o.borrow().clone()).unwrap_or_default()
    }

    /// Whether its work's events can be told to be this meeting's.
    pub fn holds(&self) -> bool {
        let open = MEETING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.meeting.is_some() && open.0 == self.meeting && open.1 == self.opened
    }

    /// Put what this thread notes down to this owner until the guard goes.
    pub fn enter(self) -> Entered {
        Entered(OWNER.with(|o| o.replace(Some(self))), std::marker::PhantomData)
    }
}

/// An owner in force on this thread ([`Owner::enter`]); the one before comes back when it goes. It stays on the
/// thread it was entered on, which it alone changes: an [`Owner`] is what goes to another thread, to enter there.
///
/// ```compile_fail
/// fn elsewhere<T: Send>(_: T) {}
/// elsewhere(alcyo_diag::Owner::default().enter());
/// ```
pub struct Entered(Option<Owner>, std::marker::PhantomData<*const ()>);

impl Drop for Entered {
    fn drop(&mut self) {
        let before = self.0.take();
        OWNER.with(|o| *o.borrow_mut() = before);
    }
}

/// The field marking an event whose meeting is known for sure ([`Owner::holds`]).
pub const OWNED: &str = "owned";

/// Where memory can be asked about: noted with every model event, and every [`SAMPLE_EVERY`] while listening.
pub fn set_memory_probe(probe: fn() -> Option<u64>) {
    let _ = PROBE.set(probe);
}

/// How much more memory the app may use, where that is known.
pub fn available_memory() -> Option<u64> {
    PROBE.get().and_then(|probe| probe())
}

/// The app started or stopped listening.
pub fn set_listening(on: bool) {
    if LISTENING.swap(on, Ordering::Relaxed) != on {
        event(if on { "speech.listening" } else { "speech.stopped" }, json!({}));
    }
}

pub(crate) fn listening() -> bool {
    LISTENING.load(Ordering::Relaxed)
}

thread_local! {
    static PURPOSE: Cell<&'static str> = const { Cell::new("") };
}

/// What the model requests made on this thread are for, until the guard goes: "summary", "consolidate".
pub struct Purpose(&'static str);

impl Purpose {
    pub fn set(purpose: &'static str) -> Self {
        Self(PURPOSE.with(|p| p.replace(purpose)))
    }
}

impl Drop for Purpose {
    fn drop(&mut self) {
        PURPOSE.with(|p| p.set(self.0));
    }
}

/// What this thread's requests are for, if it was said.
pub fn purpose() -> &'static str {
    PURPOSE.with(Cell::get)
}

/// One event as it is written: `t` first, so a reader can tell when it was without reading the rest.
pub fn record(kind: &str, fields: Value, meeting: Option<&str>, t: u64, mono: f64) -> String {
    let mut out = Map::new();
    out.insert("t".into(), json!(t));
    out.insert("mono".into(), json!((mono * 1000.0).round() / 1000.0));
    out.insert("kind".into(), json!(kind));
    if let Some(meeting) = meeting {
        out.insert("meeting".into(), json!(meeting));
    }
    if kind.starts_with("model.") || kind.starts_with("mem.") {
        if let Some(bytes) = available_memory() {
            out.insert("avail_mem".into(), json!(bytes));
        }
    }
    if let Value::Object(fields) = fields {
        out.extend(fields);
    }
    Value::Object(out).to_string()
}

/// Note that something happened, with what there is to know about it. Never waits; dropped if the app has not set
/// up its logs ([`init`]), as in tests and tools.
pub fn event(kind: &str, fields: Value) {
    if !writer::running() {
        return;
    }
    let (meeting, fields) = owned(fields);
    writer::send_event(record(kind, fields, meeting.as_deref(), now_ms(), started().elapsed().as_secs_f64()));
}

/// The meeting an event on this thread is put down to, and its fields marked [`OWNED`] where that is sure: its owner's
/// while that holds; another meeting opened since, its owner's still, unmarked; no owner, the one open now, unmarked.
fn owned(mut fields: Value) -> (Option<String>, Value) {
    let Some(owner) = OWNER.with(|o| o.borrow().clone()) else { return (meeting(), fields) };
    if let (true, Some(map)) = (owner.holds(), fields.as_object_mut()) {
        map.insert(OWNED.into(), json!(true));
    }
    (owner.meeting, fields)
}

/// Text cut to at most `chars` characters, saying how much was left out.
pub fn clip(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((at, _)) => format!("{}… [{} more characters]", &text[..at], text[at..].chars().count()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_starts_with_when_and_carries_its_meeting() {
        let line = record("model.start", json!({ "model": "a.gguf" }), Some("m-1"), 1_700_000_000_123, 2.5);
        assert!(line.starts_with("{\"t\":1700000000123,"), "{line}");
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["meeting"], "m-1");
        assert_eq!(v["kind"], "model.start");
        assert_eq!(v["model"], "a.gguf");
        assert_eq!(v["mono"], 2.5);
    }

    #[test]
    fn a_purpose_lasts_as_long_as_its_guard() {
        assert_eq!(purpose(), "");
        {
            let _summary = Purpose::set("summary");
            assert_eq!(purpose(), "summary");
            {
                let _inner = Purpose::set("consolidate");
                assert_eq!(purpose(), "consolidate");
            }
            assert_eq!(purpose(), "summary");
        }
        assert_eq!(purpose(), "");
    }

    /// The block found in 0.36.4: a summary asked in A, B opened 70 ms after, the reply 4.7 s later. Its requests,
    /// each try, are A's whenever they end, and owned only until B opens; with no owner, an event is nobody's for
    /// sure. One test, as the meeting open is the app's.
    #[test]
    fn work_is_its_owners_however_late_and_owned_only_until_another_meeting_opens() {
        set_meeting(Some("A"));
        let asked = Owner::of("A");
        let stale = asked.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            let _owner = asked.enter();
            tx.send(owned(json!({ "attempt": 1, "prompt": "A's words" }))).unwrap();
            wait.recv().unwrap();
            tx.send(owned(json!({ "attempt": 2, "prompt": "A's words" }))).unwrap();
            // Handed on, as the pipeline hands a consolidation on.
            let here = Owner::here();
            std::thread::spawn(move || {
                let _owner = here.enter();
                owned(json!({ "after": "A's board" }))
            })
            .join()
            .unwrap()
        });
        let (meeting, first) = rx.recv().unwrap();
        assert_eq!((meeting.as_deref(), &first[OWNED]), (Some("A"), &json!(true)), "the same meeting's: owned");
        set_meeting(Some("B"));
        go.send(()).unwrap();
        let (meeting, retry) = rx.recv().unwrap();
        assert_eq!(meeting.as_deref(), Some("A"), "a try ending in B is still A's");
        assert!(retry.get(OWNED).is_none(), "but no longer for sure");
        let (meeting, handed) = worker.join().unwrap();
        assert!(meeting.as_deref() == Some("A") && handed.get(OWNED).is_none());
        // Back in A, an owner from before B is not taken back: A was opened again.
        set_meeting(Some("A"));
        let _owner = stale.enter();
        assert!(owned(json!({})).1.get(OWNED).is_none());
        drop(_owner);
        assert_eq!(owned(json!({ "prompt": "x" })), (Some("A".into()), json!({ "prompt": "x" })), "no owner: the meeting open, never owned");
        let _owner = Owner::default().enter();
        assert_eq!(owned(json!({})).0, None, "an owner not known: nobody's");
        set_meeting(None);
    }

    #[test]
    fn long_text_is_clipped_with_a_count() {
        assert_eq!(clip("abc", 5), "abc");
        assert_eq!(clip("一二三四五", 2), "一二… [3 more characters]");
    }
}
