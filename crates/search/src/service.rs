//! Meeting search as a worker the app talks to by messages: it keeps an index for each meeting up to date
//! and answers queries, with every slow and blocking call on its own thread.
//!
//! The embedding model runs in its own llama-server on the CPU, apart from the board model so neither
//! waits for the other or competes for the graphics card; on the iPad, which starts no other program, the
//! app runs it inside itself instead ([`Backend`]). It starts when first needed and stops after a few idle
//! minutes. Indexes live in `<data>/search/<meeting>.index`, beside the meetings and not in their files, so
//! the meeting format and the older app are untouched.

use crate::chunk::{self, Chunk, Said, Source};
use crate::embed::{cut, Embed, Embedder};
use crate::index::{fingerprint, Index};
use crate::{rank, DIMS, FAMILY, MIN_SCORE, MODEL, WITHIN_BEST, WORD_WEIGHT};
use anyhow::{bail, ensure, Context, Result};
use alcyo_meetings::{Live, Store};
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

/// The most passages shown from any one meeting.
const PER_MEETING: usize = 3;
/// How long the embedding model is kept once nothing has asked for it.
const IDLE: Duration = Duration::from_secs(180);
/// How often an idle worker looks whether the model has been unused that long.
const POLL: Duration = Duration::from_secs(15);

/// Starts llama-server with the given arguments, tied to the app's life. The app passes it in, so this
/// crate needs nothing of how the app finds and starts its binaries.
pub type Spawn = Box<dyn Fn(&[String]) -> Result<Child> + Send>;

/// Loads the embedding model from its file inside the app, for where no server may be started (the iPad).
/// The app passes it in, so this crate needs nothing of how the model is run. It fails where the model cannot
/// be loaded, as when there is not memory enough, and the app then searches by words alone.
pub type Load = Box<dyn Fn(&Path) -> Result<Box<dyn Embed + Send>> + Send>;

/// How the worker runs the embedding model.
pub enum Backend {
    /// In a llama-server of its own, as on a computer.
    Spawn(Spawn),
    /// Inside the app.
    InProcess(Load),
}

pub enum Job {
    /// Bring these meetings' indexes up to date, in this order.
    Index(Vec<String>),
    /// Find `text` among these meetings: at most `limit` passages of where things stand, then at most
    /// `limit` of what was said.
    Find { text: String, meetings: Vec<String>, limit: usize, ticket: u64 },
    /// Forget a meeting's index, as when it is removed for good.
    Forget(String),
    /// Hold indexing, as while the app listens, when the CPU is for hearing; or go on from where it stopped.
    /// A meeting already being indexed is finished first. Questions are still answered meanwhile.
    Hold(bool),
    /// Let the model go now, as when the system is short of memory: the next question or meeting loads it again.
    Unload,
    /// Vectors for these texts as they are, for the board's guard against repeats (alcyo_agent::semantic), answered
    /// between two meetings like a question. Cut to the index's size.
    Embed { texts: Vec<String>, reply: Sender<Result<Vec<Vec<f32>>>> },
}

/// Embeds texts through the worker behind `jobs`, waiting at most `wait` for the answer: a worker busy with a long
/// meeting, or starting its model, fails the request rather than hold up whoever asked.
pub fn embed_through(jobs: Sender<Job>, wait: Duration) -> impl Fn(&[String]) -> Result<Vec<Vec<f32>>> + Send + Sync {
    let jobs = std::sync::Mutex::new(jobs);
    move |texts: &[String]| {
        let (reply, answer) = channel();
        jobs.lock().map_err(|_| anyhow::anyhow!("meeting search is stopping"))?.send(Job::Embed { texts: texts.to_vec(), reply }).map_err(|_| anyhow::anyhow!("meeting search has stopped"))?;
        match answer.recv_timeout(wait) {
            Ok(vectors) => vectors,
            Err(RecvTimeoutError::Timeout) => bail!("the meeting search model did not answer within {} ms", wait.as_millis()),
            Err(RecvTimeoutError::Disconnected) => bail!("meeting search has stopped"),
        }
    }
}

/// A passage found, with what the interface needs to show it and open the meeting there.
#[derive(Clone, Debug)]
pub struct Found {
    pub meeting: String,
    pub title: String,
    pub source: Source,
    pub text: String,
    pub score: f32,
}

impl Found {
    /// Whether a passage says where things stand, as a board or a summary does, rather than what was said.
    pub fn stands_for(source: &Source) -> bool {
        !matches!(source, Source::Transcript { .. })
    }

    pub fn stands(&self) -> bool {
        Self::stands_for(&self.source)
    }
}

pub enum Event {
    /// Indexing went on: `done` of `total` meetings looked at in this round.
    Indexing { done: usize, total: usize },
    /// A meeting's index was made again: it has `passages`, of which `embedded` had to be embedded anew.
    Indexed { meeting: String, passages: usize, embedded: usize },
    Found { ticket: u64, hits: Vec<Found> },
    Failed(String),
}

/// The passages of a meeting, and the text its index fingerprint is taken from.
pub fn passages(live: &Live) -> Vec<Chunk> {
    // The corrected words, and for an edited line what was heard too, so either finds it (#362). Deleted lines and
    // lines merged into another are not part of the transcript.
    let places: Vec<usize> = alcyo_meetings::shown(&live.lines).map(|(i, _)| i).collect();
    let texts: Vec<(Option<&str>, String)> = alcyo_meetings::shown(&live.lines)
        .map(|(_, l)| {
            let text = l["text"].as_str().unwrap_or_default();
            let text = match alcyo_meetings::edit::heard(l).map(|(heard, _)| heard).filter(|heard| *heard != text) {
                Some(heard) => format!("{text} ({heard})"),
                None => text.to_string(),
            };
            (l["speaker"].as_str(), text)
        })
        .collect();
    let said: Vec<Said> = texts.iter().map(|(speaker, text)| Said { speaker: *speaker, text }).collect();
    let mut out = chunk::transcript(&said);
    // Passages name lines by their place in the meeting, which the gone lines still hold.
    for chunk in &mut out {
        if let Source::Transcript { first, last } = &mut chunk.source {
            *first = places.get(*first).copied().unwrap_or(*first);
            *last = places.get(*last).copied().unwrap_or(*last);
        }
    }
    for (page, (graph, _)) in live.board_pages().iter().enumerate() {
        out.extend(chunk::board(page, graph));
    }
    out.extend(chunk::summary(live.summary()));
    out
}

/// The embedding model while it is loaded.
struct Loaded {
    embed: Box<dyn Embed + Send>,
    /// The server it is asked through, where it runs in one: stopped when this is dropped.
    child: Option<Child>,
    last_used: Instant,
}

impl Loaded {
    fn alive(&mut self) -> bool {
        self.child.as_mut().is_none_or(|c| matches!(c.try_wait(), Ok(None)))
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Worker {
    store: Store,
    folder: PathBuf,
    model: PathBuf,
    backend: Backend,
    loaded: Option<Loaded>,
    /// How long the model is kept unused: [`IDLE`], but shorter in tests.
    idle: Duration,
    /// Indexes read from disk, with the time of the file they came from.
    cache: HashMap<String, (SystemTime, Index)>,
}

/// Where a meeting's index is kept, under the app's data folder.
fn index_path(folder: &Path, meeting: &str) -> PathBuf {
    folder.join(format!("{meeting}.index"))
}

/// How many of these meetings have no index yet, as before the first search on this computer. The app
/// says so while it builds them, as that takes a while; keeping indexes up to date afterwards does not.
pub fn unindexed(data: &Path, meetings: &[String]) -> usize {
    let folder = data.join("search");
    meetings.iter().filter(|m| !index_path(&folder, m).is_file()).count()
}

impl Worker {
    fn path(&self, meeting: &str) -> PathBuf {
        index_path(&self.folder, meeting)
    }

    fn embedder(&mut self) -> Result<&mut Loaded> {
        if self.loaded.as_mut().is_some_and(Loaded::alive) {
            let loaded = self.loaded.as_mut().expect("checked");
            loaded.last_used = Instant::now();
            return Ok(loaded);
        }
        self.loaded = None;
        if !self.model.is_file() {
            bail!("the meeting search model is not downloaded");
        }
        let loaded = match &self.backend {
            Backend::Spawn(spawn) => serve(spawn, &self.model)?,
            Backend::InProcess(load) => Loaded { embed: load(&self.model).context("loading the meeting search model")?, child: None, last_used: Instant::now() },
        };
        Ok(self.loaded.insert(loaded))
    }

    /// Vectors for these texts, cut to the index's size, whichever way the model runs.
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let vectors = self.embedder()?.embed.embed(texts)?;
        ensure!(vectors.len() == texts.len(), "asked for {} vectors, got {}", texts.len(), vectors.len());
        Ok(vectors.iter().map(|v| cut(v, DIMS)).collect())
    }

    /// Let the model go once it has not been asked for a while, to give its memory back.
    fn unload_if_idle(&mut self) {
        if self.loaded.as_ref().is_some_and(|l| l.last_used.elapsed() > self.idle) {
            self.loaded = None;
        }
    }

    /// Make one meeting's index again if what it was made from has changed. Passages it already had, read
    /// with the same title, keep their vectors, so a meeting that grew by a few lines costs only those.
    /// Says how many passages it has, and how many were embedded.
    fn index(&mut self, meeting: &str) -> Result<Option<(usize, usize)>> {
        let Some(loaded) = self.store.load(meeting)? else { return Ok(None) };
        let live = Live::from_loaded(loaded);
        let chunks = passages(&live);
        let content: String = std::iter::once(live.title().to_string()).chain(chunks.iter().map(|c| c.text.clone())).collect::<Vec<_>>().join("\n\u{1f}");
        let print = fingerprint(MODEL, DIMS, &content);
        let path = self.path(meeting);
        let before = Index::load(&path).ok();
        if before.as_ref().is_some_and(|i| i.fingerprint == print) {
            return Ok(None);
        }
        let title = live.title().to_string();
        let texts: Vec<String> = chunks.iter().map(|c| FAMILY.passage(&title, &c.text)).collect();
        let known: HashMap<String, Vec<f32>> = before
            .filter(|i| i.same_kind(&print))
            .map(|i| i.chunks.iter().enumerate().map(|(n, c)| (FAMILY.passage(&i.title, &c.text), i.vector(n).to_vec())).collect())
            .unwrap_or_default();
        let missing: Vec<String> = texts.iter().filter(|t| !known.contains_key(*t)).cloned().collect();
        let fresh: HashMap<String, Vec<f32>> = if missing.is_empty() { HashMap::new() } else { missing.iter().cloned().zip(self.embed(&missing)?).collect() };
        let vectors: Vec<Vec<f32>> = texts.iter().map(|t| known.get(t).or_else(|| fresh.get(t)).cloned().expect("every passage has a vector")).collect();
        let (count, embedded) = (chunks.len(), missing.len());
        std::fs::create_dir_all(&self.folder)?;
        Index::new(print, DIMS, chunks, vectors).titled(&title).save(&path)?;
        self.cache.remove(meeting);
        Ok(Some((count, embedded)))
    }

    /// An index from disk, read again only when its file changed.
    fn load(&mut self, meeting: &str) -> Option<&Index> {
        let path = self.path(meeting);
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
        let fresh = self.cache.get(meeting).is_some_and(|(at, _)| *at == modified);
        if !fresh {
            let index = Index::load(&path).ok()?;
            self.cache.insert(meeting.to_string(), (modified, index));
        }
        self.cache.get(meeting).map(|(_, i)| i)
    }

    fn find(&mut self, text: &str, meetings: &[String], limit: usize) -> Result<Vec<Found>> {
        let query = self.embed(&[FAMILY.query(text)])?.remove(0);
        let titles: HashMap<String, String> = self.store.list().unwrap_or_default().into_iter().map(|m| (m.id, m.title)).collect();
        let mut indexes = vec![];
        for id in meetings {
            if let Some(index) = self.load(id) {
                indexes.push((id.clone(), index.clone()));
            }
        }
        let hits = rank(&indexes, &query, text, WORD_WEIGHT, usize::MAX);
        // Where things stand (boards and summaries, as the meeting left them) and what was said on the way
        // (the transcript) answer different questions, so each is cut on its own: a conclusion a little less
        // like the question than some remark is still the answer.
        let mut out = vec![];
        for stands in [true, false] {
            let group: Vec<_> = hits.iter().filter(|h| Found::stands_for(&h.chunk.source) == stands).collect();
            // Nothing that matches only weakly, by itself or next to what matched best: no answer beats a wrong one.
            let best = group.first().map_or(0.0, |h| h.score);
            // A few passages from each meeting at most, so one long meeting does not crowd out the rest.
            let mut per_meeting: HashMap<&str, usize> = HashMap::new();
            // The same words in one meeting, as a node kept on two boards, are shown once.
            let mut seen: std::collections::HashSet<(&str, &str)> = std::collections::HashSet::new();
            out.extend(
                group
                    .into_iter()
                    .filter(|h| h.score >= MIN_SCORE && h.score >= best - WITHIN_BEST)
                    .filter(|h| seen.insert((h.meeting, h.chunk.text.as_str())))
                    .filter(|h| {
                        let seen = per_meeting.entry(h.meeting).or_default();
                        *seen += 1;
                        *seen <= PER_MEETING
                    })
                    .take(limit)
                    .map(|h| Found { meeting: h.meeting.to_string(), title: titles.get(h.meeting).cloned().unwrap_or_default(), source: h.chunk.source.clone(), text: h.chunk.text.clone(), score: h.score }),
            );
        }
        Ok(out)
    }
}

/// Start llama-server for the model on a free port and wait until it has loaded it.
fn serve(spawn: &Spawn, model: &Path) -> Result<Loaded> {
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let args: Vec<String> = [
        "-m", &model.to_string_lossy(), "--embeddings", "--host", "127.0.0.1", "--port", &port.to_string(),
        // On the CPU, a few passages at a time, each well within the model's context.
        "-c", "8192", "-np", "4", "-b", "2048", "-ub", "2048", "--device", "none", "-ngl", "0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let child = spawn(&args).context("starting the meeting search model")?;
    let base = format!("http://127.0.0.1:{port}");
    let health = format!("{base}/health");
    // Dropped on the way out, it stops a server that did not come up.
    let mut server = Loaded { embed: Box::new(Embedder::local(&base, FAMILY, DIMS)), child: Some(child), last_used: Instant::now() };
    let started = Instant::now();
    // Its own server, asked straight (crate::embed::local_agent).
    let asking = crate::embed::local_agent(Duration::from_secs(2));
    loop {
        if asking.get(&health).call().is_ok_and(|r| r.status() == 200) {
            return Ok(server);
        }
        if !server.alive() {
            bail!("the meeting search model stopped while starting");
        }
        if started.elapsed() > Duration::from_secs(60) {
            bail!("the meeting search model did not start within a minute");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Start the worker, with the model in a llama-server of its own. `data` is the app's data folder (the one
/// holding `meetings/`), `model` the embedding model's file. Dropping the sender stops it, and its server
/// with it.
pub fn start(data: &Path, model: PathBuf, spawn: Spawn) -> (Sender<Job>, Receiver<Event>) {
    start_with(data, model, Backend::Spawn(spawn))
}

/// Start the worker, with the model run either way. Where the model cannot be started or loaded, the job
/// that needed it is answered with [`Event::Failed`], and the next one tries again.
pub fn start_with(data: &Path, model: PathBuf, backend: Backend) -> (Sender<Job>, Receiver<Event>) {
    run(data, model, backend, IDLE)
}

fn run(data: &Path, model: PathBuf, backend: Backend, idle: Duration) -> (Sender<Job>, Receiver<Event>) {
    let (jobs, inbox) = channel::<Job>();
    let (outbox, events) = channel::<Event>();
    let mut worker = Worker { store: Store::new(data.to_path_buf()), folder: data.join("search"), model, backend, loaded: None, idle, cache: HashMap::new() };
    let poll = POLL.min(idle / 2);
    std::thread::Builder::new()
        .name("meeting search".into())
        .spawn(move || {
            // Meetings waiting to be indexed, and how far through this round it is. A question asked
            // meanwhile is answered between two meetings, not after all of them.
            let mut todo: VecDeque<String> = VecDeque::new();
            let (mut done, mut total) = (0, 0);
            let mut held = false;
            loop {
                let job = if todo.is_empty() || held {
                    match inbox.recv_timeout(poll) {
                        Ok(job) => Some(job),
                        Err(RecvTimeoutError::Timeout) => {
                            worker.unload_if_idle();
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                } else {
                    match inbox.try_recv() {
                        Ok(job) => Some(job),
                        Err(TryRecvError::Empty) => None,
                        Err(TryRecvError::Disconnected) => return,
                    }
                };
                let reply = match job {
                    Some(Job::Index(meetings)) => {
                        for id in meetings {
                            if !todo.contains(&id) {
                                todo.push_back(id);
                                total += 1;
                            }
                        }
                        continue;
                    }
                    Some(Job::Find { text, meetings, limit, ticket }) => match worker.find(&text, &meetings, limit) {
                        Ok(hits) => Event::Found { ticket, hits },
                        Err(e) => Event::Failed(format!("{e:#}")),
                    },
                    Some(Job::Forget(id)) => {
                        let _ = std::fs::remove_file(worker.path(&id));
                        worker.cache.remove(&id);
                        todo.retain(|t| *t != id);
                        continue;
                    }
                    Some(Job::Hold(hold)) => {
                        held = hold;
                        continue;
                    }
                    Some(Job::Unload) => {
                        worker.loaded = None;
                        continue;
                    }
                    Some(Job::Embed { texts, reply }) => {
                        let _ = reply.send(worker.embed(&texts));
                        continue;
                    }
                    None => {
                        let id = todo.pop_front().expect("there is a meeting to index");
                        let _ = outbox.send(Event::Indexing { done, total });
                        let result = worker.index(&id);
                        done += 1;
                        let reply = match result {
                            Ok(Some((passages, embedded))) => Some(Event::Indexed { meeting: id, passages, embedded }),
                            Ok(None) => None,
                            Err(e) => {
                                todo.clear();
                                Some(Event::Failed(format!("{e:#}")))
                            }
                        };
                        if let Some(reply) = reply {
                            if outbox.send(reply).is_err() {
                                return;
                            }
                        }
                        if !todo.is_empty() {
                            continue;
                        }
                        let finished = Event::Indexing { done: total, total };
                        (done, total) = (0, 0);
                        finished
                    }
                };
                if outbox.send(reply).is_err() {
                    return;
                }
            }
        })
        .expect("a thread for meeting search");
    (jobs, events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn passages_find_edited_lines_by_either_text_and_skip_gone_ones() {
        let serde_json::Value::Object(raw) = json!({ "id": "m", "lines": [
            { "text": "这一句被删掉了，内容很长很长很长", "speaker": "B", "ms": 1, "deleted": true },
            { "text": "那就先留着选项一，再看看结算怎么算", "speaker": "E", "ms": 1, "heard": { "text": "那就删掉选项一，再看看结算怎么算" } },
            { "text": "固定费用每个月要算清楚才行", "speaker": "D", "ms": 1 },
        ] }) else { unreachable!() };
        let live = Live::from_loaded(alcyo_meetings::Loaded { raw, origin: alcyo_meetings::Origin::Current, revision: 0 });
        let all = passages(&live);
        let said = all.iter().find(|c| matches!(c.source, Source::Transcript { .. })).unwrap();
        assert!(said.text.contains("先留着选项一") && said.text.contains("删掉选项一"), "{}", said.text);
        assert!(!said.text.contains("被删掉了"));
        assert!(matches!(said.source, Source::Transcript { first: 1, .. }), "named by its place in the meeting: {:?}", said.source);
    }

    #[test]
    fn indexing_waits_while_held_and_goes_on_after() {
        let data = std::env::temp_dir().join(format!("alcyo-held-{}", std::process::id()));
        let spawn: Spawn = Box::new(|_| bail!("no model in this test"));
        let (jobs, events) = start(&data, data.join("model.gguf"), spawn);
        jobs.send(Job::Hold(true)).unwrap();
        jobs.send(Job::Index(vec!["a".into(), "b".into()])).unwrap();
        assert!(events.recv_timeout(Duration::from_millis(400)).is_err(), "nothing is indexed while held");
        jobs.send(Job::Hold(false)).unwrap();
        assert!(events.recv_timeout(Duration::from_secs(5)).is_ok(), "indexing goes on once let go");
        drop(jobs);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A stand-in for the model: each word of a text, after the family's prefix, adds to one of the first
    /// `DIMS` values of a vector of the model's full size, so texts that share words are near and the rest of
    /// the vector is left for the cut to drop.
    fn fake_vector(text: &str) -> Vec<f32> {
        let body = text.rsplit(" | ").next().unwrap_or(text);
        let body = body.split_once(": ").map_or(body, |(_, rest)| rest);
        let mut v = vec![0.0; 768];
        for word in crate::rank::words(body) {
            let hash = word.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
            v[hash as usize % DIMS] += 1.0;
        }
        v
    }

    /// A model inside the app that counts how often it is let go.
    struct Fake {
        dropped: Arc<AtomicUsize>,
    }

    impl Embed for Fake {
        fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            Ok(texts.iter().map(|t| fake_vector(t)).collect())
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.dropped.fetch_add(1, Ordering::SeqCst);
        }
    }

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A data folder with two meetings and a model file, which the fake models never read.
    fn folder(name: &str) -> PathBuf {
        let data = std::env::temp_dir().join(format!("alcyo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let meetings = data.join("meetings/v2");
        std::fs::create_dir_all(&meetings).unwrap();
        let meeting = |id: &str, title: &str, lines: &[&str]| {
            let lines: Vec<_> = lines.iter().map(|t| json!({ "text": t, "speaker": "A" })).collect();
            std::fs::write(meetings.join(format!("{id}.json")), json!({ "version": 2, "id": id, "title": title, "lines": lines }).to_string()).unwrap();
        };
        meeting("20260101-000000-aaaa", "Release review", &["We moved the ship date from Friday to Tuesday.", "Load testing has to finish before launch."]);
        meeting("20260101-000000-bbbb", "物业例会", &["地下车库的车位按先来后到分配。", "物业费下个月起按季度收。"]);
        std::fs::write(data.join("model.gguf"), b"").unwrap();
        data
    }

    fn wait(events: &Receiver<Event>, want: &dyn Fn(&Event) -> bool) -> Event {
        loop {
            let event = events.recv_timeout(Duration::from_secs(10)).expect("an answer from the worker");
            if let Event::Failed(e) = &event {
                panic!("{e}");
            }
            if want(&event) {
                return event;
            }
        }
    }

    #[test]
    fn a_model_inside_the_app_indexes_and_finds() {
        let data = folder("in-process");
        // A closure is a model too, as the app hands one over.
        let load: Load = Box::new(|_| Ok(Box::new(|texts: &[String]| -> Result<Vec<Vec<f32>>> { Ok(texts.iter().map(|t| fake_vector(t)).collect()) })));
        let (jobs, events) = start_with(&data, data.join("model.gguf"), Backend::InProcess(load));
        let ids = vec!["20260101-000000-aaaa".to_string(), "20260101-000000-bbbb".to_string()];
        jobs.send(Job::Index(ids.clone())).unwrap();
        wait(&events, &|e| matches!(e, Event::Indexing { done, total } if done == total));
        // The model's full vectors are kept cut to the index's size, as the server's are.
        let index = Index::load(&data.join("search/20260101-000000-aaaa.index")).unwrap();
        assert_eq!(index.dims, DIMS);
        assert!((index.vector(0).iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-4, "at unit length");
        jobs.send(Job::Find { text: "when did the ship date move".into(), meetings: ids, limit: 3, ticket: 7 }).unwrap();
        let Event::Found { ticket, hits } = wait(&events, &|e| matches!(e, Event::Found { .. })) else { unreachable!() };
        assert_eq!(ticket, 7);
        assert!(!hits.is_empty() && hits.iter().all(|h| h.meeting == "20260101-000000-aaaa"), "{:?}", hits.iter().map(|h| &h.text).collect::<Vec<_>>());
        assert_eq!(hits[0].title, "Release review");
        drop(jobs);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_board_embeds_through_the_worker_and_fails_fast_without_a_model() {
        let data = folder("board-embed");
        let load: Load = Box::new(|_| Ok(Box::new(|texts: &[String]| -> Result<Vec<Vec<f32>>> { Ok(texts.iter().map(|t| fake_vector(t)).collect()) })));
        let (jobs, _events) = start_with(&data, data.join("model.gguf"), Backend::InProcess(load));
        let embed = embed_through(jobs.clone(), Duration::from_secs(5));
        let v = embed(&["use a rubber case".into(), "battery".into()]).unwrap();
        assert_eq!((v.len(), v[0].len()), (2, DIMS));
        // No model file: an error at once, not a wait.
        let spawn: Spawn = Box::new(|_| bail!("never started"));
        let (none, _e) = start(&data, data.join("missing.gguf"), spawn);
        let started = Instant::now();
        assert!(embed_through(none, Duration::from_secs(5))(&["x".into()]).is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(jobs);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_model_inside_the_app_is_let_go_when_idle() {
        let data = folder("in-process-idle");
        let (loads, drops) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let load: Load = {
            let (loads, drops) = (loads.clone(), drops.clone());
            Box::new(move |_| {
                loads.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Fake { dropped: drops.clone() }))
            })
        };
        let (jobs, events) = run(&data, data.join("model.gguf"), Backend::InProcess(load), Duration::from_millis(300));
        let find = |ticket| Job::Find { text: "ship date".into(), meetings: vec![], limit: 3, ticket };
        jobs.send(find(1)).unwrap();
        jobs.send(find(2)).unwrap();
        wait(&events, &|e| matches!(e, Event::Found { ticket: 2, .. }));
        assert_eq!((loads.load(Ordering::SeqCst), drops.load(Ordering::SeqCst)), (1, 0), "loaded once for both questions");
        let since = Instant::now();
        while drops.load(Ordering::SeqCst) == 0 && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(drops.load(Ordering::SeqCst), 1, "let go once idle");
        jobs.send(find(3)).unwrap();
        wait(&events, &|e| matches!(e, Event::Found { ticket: 3, .. }));
        assert_eq!(loads.load(Ordering::SeqCst), 2, "loaded again when asked");
        drop(jobs);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_model_inside_the_app_is_let_go_when_memory_runs_short() {
        let data = folder("in-process-unload");
        let (loads, drops) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let load: Load = {
            let (loads, drops) = (loads.clone(), drops.clone());
            Box::new(move |_| {
                loads.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Fake { dropped: drops.clone() }))
            })
        };
        // Kept for a minute when idle, but let go at once when asked.
        let (jobs, events) = run(&data, data.join("model.gguf"), Backend::InProcess(load), Duration::from_secs(60));
        let find = |ticket| Job::Find { text: "ship date".into(), meetings: vec![], limit: 3, ticket };
        jobs.send(find(1)).unwrap();
        wait(&events, &|e| matches!(e, Event::Found { ticket: 1, .. }));
        jobs.send(Job::Unload).unwrap();
        let since = Instant::now();
        while drops.load(Ordering::SeqCst) == 0 && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(drops.load(Ordering::SeqCst), 1, "let go when asked");
        jobs.send(find(2)).unwrap();
        wait(&events, &|e| matches!(e, Event::Found { ticket: 2, .. }));
        assert_eq!(loads.load(Ordering::SeqCst), 2, "loaded again when asked");
        drop(jobs);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_model_that_will_not_load_fails_the_job() {
        let data = folder("in-process-fails");
        let load: Load = Box::new(|_| bail!("not enough memory for the search model"));
        let (jobs, events) = start_with(&data, data.join("model.gguf"), Backend::InProcess(load));
        jobs.send(Job::Find { text: "ship date".into(), meetings: vec!["20260101-000000-aaaa".into()], limit: 3, ticket: 1 }).unwrap();
        let Ok(Event::Failed(e)) = events.recv_timeout(Duration::from_secs(10)) else { panic!("the question fails") };
        assert!(e.contains("not enough memory"), "{e}");
        // Indexing too, and the worker goes on answering.
        jobs.send(Job::Index(vec!["20260101-000000-aaaa".into()])).unwrap();
        let failed = (0..3).filter_map(|_| events.recv_timeout(Duration::from_secs(10)).ok()).any(|e| matches!(e, Event::Failed(_)));
        assert!(failed, "indexing fails");
        // No model file at all says so before trying.
        let (jobs, events) = start_with(&data, data.join("missing.gguf"), Backend::InProcess(Box::new(|_| unreachable!("not asked"))));
        jobs.send(Job::Find { text: "x".into(), meetings: vec![], limit: 3, ticket: 1 }).unwrap();
        let Ok(Event::Failed(e)) = events.recv_timeout(Duration::from_secs(10)) else { panic!("the question fails") };
        assert!(e.contains("not downloaded"), "{e}");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn meetings_without_an_index_are_counted() {
        let data = std::env::temp_dir().join(format!("alcyo-unindexed-{}", std::process::id()));
        let meetings = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(unindexed(&data, &meetings), 3, "no search folder at all");
        std::fs::create_dir_all(data.join("search")).unwrap();
        std::fs::write(data.join("search/b.index"), b"").unwrap();
        assert_eq!(unindexed(&data, &meetings), 2);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The whole round on a real model: index two meetings, then find one by what it means. Skipped where
    /// the model (eval/search/.models, or ALCYO_SEARCH_MODEL) or llama-server (resources/llama, or the folder
    /// in ALCYO_LLAMA_SERVER_DIR) is not there.
    #[test]
    fn a_question_finds_its_meeting_by_meaning() {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let model = std::env::var_os("ALCYO_SEARCH_MODEL").map_or_else(|| root.join("eval/search/.models/embeddinggemma-300M-Q8_0.gguf"), PathBuf::from);
        let binaries = std::env::var_os("ALCYO_LLAMA_SERVER_DIR").map_or_else(|| root.join("resources/llama"), PathBuf::from);
        if !model.is_file() || !binaries.join("llama-server").is_file() {
            eprintln!("skipped: no search model or llama-server here");
            return;
        }
        let data = std::env::temp_dir().join(format!("alcyo-search-service-{}", std::process::id()));
        let meetings = data.join("meetings/v2");
        std::fs::create_dir_all(&meetings).unwrap();
        let meeting = |id: &str, title: &str, lines: &[&str]| {
            let lines: Vec<_> = lines.iter().map(|t| json!({ "text": t, "speaker": "A" })).collect();
            std::fs::write(meetings.join(format!("{id}.json")), json!({ "version": 2, "id": id, "title": title, "lines": lines }).to_string()).unwrap();
        };
        meeting("20260101-000000-aaaa", "Release review", &["We moved the ship date from Friday to Tuesday.", "Load testing has to finish before launch."]);
        meeting("20260101-000000-bbbb", "物业例会", &["地下车库的车位按先来后到分配。", "物业费下个月起按季度收。"]);
        let spawn: Spawn = Box::new(move |args| {
            let mut cmd = std::process::Command::new(binaries.join("llama-server"));
            cmd.env("LD_LIBRARY_PATH", &binaries).args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            Ok(cmd.spawn()?)
        });
        let (jobs, events) = start(&data, model, spawn);
        let ids = vec!["20260101-000000-aaaa".to_string(), "20260101-000000-bbbb".to_string()];
        jobs.send(Job::Index(ids.clone())).unwrap();
        let wait = |want: &dyn Fn(&Event) -> bool| loop {
            let event = events.recv_timeout(Duration::from_secs(120)).expect("an answer from the worker");
            if let Event::Failed(e) = &event {
                panic!("{e}");
            }
            if want(&event) {
                return event;
            }
        };
        wait(&|e| matches!(e, Event::Indexing { done, total } if done == total));
        assert!(data.join("search/20260101-000000-aaaa.index").is_file());
        jobs.send(Job::Find { text: "when are we shipping now?".into(), meetings: ids.clone(), limit: 3, ticket: 1 }).unwrap();
        let Event::Found { hits, .. } = wait(&|e| matches!(e, Event::Found { .. })) else { unreachable!() };
        assert_eq!(hits[0].meeting, "20260101-000000-aaaa", "{:?}", hits.iter().map(|h| &h.text).collect::<Vec<_>>());
        assert_eq!(hits[0].title, "Release review");
        // Across languages: an English question about the Chinese meeting.
        jobs.send(Job::Find { text: "how is the parking garage shared out".into(), meetings: ids, limit: 3, ticket: 2 }).unwrap();
        let Event::Found { hits, .. } = wait(&|e| matches!(e, Event::Found { .. })) else { unreachable!() };
        assert_eq!(hits[0].meeting, "20260101-000000-bbbb");
        // A meeting that grew by a line embeds only the passages at its end, not the whole meeting again.
        let long: Vec<String> = (1..=14).map(|i| format!("Item {i} of the plan: the team reviewed the budget, the schedule and the risks for part {i} in detail.")).collect();
        let lines: Vec<&str> = long.iter().map(String::as_str).collect();
        meeting("20260101-000000-cccc", "Planning", &lines);
        jobs.send(Job::Index(vec!["20260101-000000-cccc".into()])).unwrap();
        let Event::Indexed { passages, embedded, .. } = wait(&|e| matches!(e, Event::Indexed { .. })) else { unreachable!() };
        assert_eq!(embedded, passages);
        let mut grown = lines.clone();
        grown.push("One more thing: the launch moves to Tuesday.");
        meeting("20260101-000000-cccc", "Planning", &grown);
        jobs.send(Job::Index(vec!["20260101-000000-cccc".into()])).unwrap();
        let Event::Indexed { passages, embedded, .. } = wait(&|e| matches!(e, Event::Indexed { .. })) else { unreachable!() };
        assert!(passages >= 4 && embedded <= 2, "{embedded} of {passages} embedded again");
        // A second round leaves unchanged meetings as they are.
        let before = std::fs::metadata(data.join("search/20260101-000000-aaaa.index")).unwrap().modified().unwrap();
        jobs.send(Job::Index(vec!["20260101-000000-aaaa".into()])).unwrap();
        wait(&|e| matches!(e, Event::Indexing { done, total } if done == total));
        assert_eq!(std::fs::metadata(data.join("search/20260101-000000-aaaa.index")).unwrap().modified().unwrap(), before);
        drop(jobs);
        let _ = std::fs::remove_dir_all(&data);
    }
}
