//! The board models too large for the installer: what can be downloaded, and downloading it.
//!
//! Every file is on Alcyo's own mirror (models.alcyo.app, a Cloudflare R2 bucket filled by the models-mirror
//! workflow) as well as upstream. The mirror and ModelScope are probed at the start of every file and the one
//! that would bring it soonest is taken; the download keeps watching it and moves on, keeping what arrived, to
//! one measured several times faster. Hugging Face and the others follow only if those fail. The same file from
//! any source is verified the same way. Unfinished data waits in `<name>.part`, so a cancelled or broken
//! download resumes. The file only takes its real name after its size and SHA-256 match, so a damaged download
//! is never used.

pub mod about;
pub mod compare;
pub mod net;
pub mod voice;
use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Which model to use, in the same file the older app reads.
const SELECTED: &str = "selected.txt";
/// Room left over after a download, so the disk does not end up completely full.
const SPACE_MARGIN: u64 = 1_000_000_000;
const CHUNK: usize = 1 << 20;
const STALL: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub url: String,
    /// Skip any system proxy: domestic mirrors are far slower through one.
    pub direct: bool,
    /// Raced against the other preferred sources at the start, the fastest taken. The rest are fallbacks,
    /// tried in their order only once the preferred ones have failed.
    pub preferred: bool,
}

/// Alcyo's own copy of every model and voice file, served from Cloudflare R2.
pub const MIRROR: &str = "https://models.alcyo.app";

/// Where a file lives on the mirror: `<kind>/<first 16 hex of its SHA-256>/<file>`. The hash in the key means
/// a key never changes content, so the mirror can be cached forever, and a new upstream file takes a new key.
pub fn mirror_key(kind: &str, sha256: &str, file: &str) -> String {
    format!("{kind}/{}/{file}", &sha256[..16.min(sha256.len())])
}

impl Source {
    /// The file on Alcyo's mirror, through the system's proxy like any foreign site.
    pub fn mirror(key: &str) -> Self {
        Self { name: "Alcyo".into(), url: format!("{MIRROR}/{key}"), direct: false, preferred: true }
    }

    pub fn modelscope(path: &str) -> Self {
        Self { name: "ModelScope".into(), url: format!("https://modelscope.cn/models/{path}"), direct: true, preferred: true }
    }

    /// A Hugging Face path, on hf-mirror and then Hugging Face itself.
    pub fn huggingface(path: &str) -> [Self; 2] {
        [
            Self { name: "hf-mirror".into(), url: format!("https://hf-mirror.com/{path}"), direct: false, preferred: false },
            Self { name: "Hugging Face".into(), url: format!("https://huggingface.co/{path}"), direct: false, preferred: false },
        ]
    }
}

#[derive(Clone, Debug)]
pub struct Model {
    pub id: &'static str,
    pub label: &'static str,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    /// What it falls short on, in English and Chinese. A model with a caveat is never recommended.
    pub note: Option<(&'static str, &'static str)>,
    pub sources: Vec<Source>,
}

/// The mirror's copy and ModelScope's, raced, then hf-mirror and Hugging Face.
fn sources(key: String, modelscope: &str, huggingface: &str) -> Vec<Source> {
    let mut all = vec![Source::mirror(&key), Source::modelscope(modelscope)];
    all.extend(Source::huggingface(huggingface));
    all
}

/// A board model's entry; its mirror key is under `board/`.
fn board(id: &'static str, label: &'static str, file: &str, size: u64, sha256: &str, note: Option<(&'static str, &'static str)>, modelscope: &str, huggingface: &str) -> Model {
    Model {
        id,
        label,
        file: file.into(),
        size,
        sha256: sha256.into(),
        note,
        sources: sources(mirror_key("board", sha256, file), modelscope, huggingface),
    }
}

/// The best boards first, as the first one present is used when none was chosen; among those without a
/// caveat, smallest first. Qwen's files and hashes are the older app's, so a model it downloaded is reused.
pub fn catalog() -> Vec<Model> {
    vec![
        // The board model by default since #306: on the dev set 0.735 item F1 against Qwen3.5-4B's 0.609, and
        // 0.46 against 0.17 on a real meeting, as steady between passes, at the same speed. It reads no images.
        // Hugging Face pinned to the revision measured; ModelScope has no revisions, and the hash holds it.
        board(
            "qwen3-4b-2507",
            "Qwen3-4B",
            "Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
            2_497_281_120,
            "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
            None,
            "unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/master/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
            "unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/a06e946bb6b655725eafa393f4a9745d460374c9/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
        ),
        // Kept for reading images: its vision add-on understands a picture, not only its text.
        board(
            "qwen3.5-4b",
            "Qwen3.5-4B",
            "Qwen3.5-4B-Q4_K_M.gguf",
            2_740_937_888,
            "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
            Some(("Reads images with its vision add-on; draws boards less well than Qwen3-4B", "可以装看图插件读懂图片；画板书不如 Qwen3-4B")),
            "unsloth/Qwen3.5-4B-GGUF/resolve/master/Qwen3.5-4B-Q4_K_M.gguf",
            "unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf",
        ),
    ]
}

/// The model offered first: the first without a caveat. Every model in the catalog runs on any machine, so
/// graphics memory no longer decides it (Qwen3.5-9B, the one that needed 6 GB, was dropped).
pub fn recommended() -> &'static str {
    let models = catalog();
    models.iter().find(|m| m.note.is_none()).unwrap_or(&models[0]).id
}

/// What lets a board model read images, by the board model's file name. It is downloaded the same way
/// and never chosen as a model itself.
pub fn vision_for(model_file: &str) -> Option<Model> {
    if !model_file.starts_with("Qwen3.5-4B") {
        return None;
    }
    let (file, sha256) = ("Qwen3.5-4B-mmproj-F16.gguf", "cd88edcf8d031894960bb0c9c5b9b7e1fea6ebee02b9f7ce925a00d12891f864");
    let repo = "unsloth/Qwen3.5-4B-GGUF";
    Some(Model {
        id: "qwen3.5-4b-vision",
        label: "Vision add-on · Qwen3.5-4B",
        file: file.into(),
        size: 672_423_616,
        sha256: sha256.into(),
        note: None,
        sources: sources(mirror_key("vision", sha256, file), &format!("{repo}/resolve/master/mmproj-F16.gguf"), &format!("{repo}/resolve/main/mmproj-F16.gguf")),
    })
}

/// What finds things in past meetings by what they mean: EmbeddingGemma 300M, never chosen as a board model.
/// Every package carries it (`alcyo-tools fetch search`); a checkout without it downloads it when meeting
/// search is turned on. It is used and shipped under the Gemma Terms of Use (assets/licenses/gemma-*).
pub fn embedding() -> Model {
    let (file, sha256) = ("embeddinggemma-300M-Q8_0.gguf", "b5ce9d77a3fc4b3b39ccb5643c36777911cc4eb46a66962eadfa3f5f60490d63");
    let path = format!("ggml-org/embeddinggemma-300M-GGUF/resolve/{{}}/{file}");
    Model {
        id: "embeddinggemma-300m",
        label: "Meeting search · EmbeddingGemma 300M",
        file: file.to_string(),
        size: 333_590_944,
        sha256: sha256.to_string(),
        note: None,
        sources: sources(mirror_key("search", sha256, file), &path.replace("{}", "master"), &path.replace("{}", "main")),
    }
}

pub fn installed(model: &Model, dir: &Path) -> bool {
    present(&dir.join(&model.file))
}

/// Whether a model file is there to use: a file with something in it. An empty one, as an interrupted copy or a
/// full disk can leave, was taken as installed and in use, so it could not be downloaded again; it is not one.
/// Only the length is looked at, never the contents, so a custom file of any size still counts.
fn present(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// The file the user chose, or else the first one present.
pub fn current(dir: &Path) -> Option<PathBuf> {
    let chosen = fs::read_to_string(dir.join(SELECTED)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    // A choice since taken out of the catalog falls back to what is in it, as if nothing had been chosen.
    let listed = |file: &String| catalog().iter().any(|m| &m.file == file);
    if let Some(path) = chosen.filter(listed).map(|file| dir.join(file)).filter(|p| present(p)) {
        return Some(path);
    }
    catalog().iter().find(|m| installed(m, dir)).map(|m| dir.join(&m.file))
}

pub fn select(model: &Model, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join(SELECTED), &model.file).context("saving the chosen model")
}

fn part_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// Bytes free on the disk holding `dir`.
#[cfg(windows)]
pub fn free_space(dir: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0_u64;
    // SAFETY: `wide` is a NUL-terminated path and `free` is written by the call.
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(free)
}

/// Bytes free on the disk holding `dir`.
#[cfg(unix)]
pub fn free_space(dir: &Path) -> Result<u64> {
    let path = CString::new(dir.as_os_str().as_bytes())?;
    // SAFETY: `path` is a valid C string and `stat` is written by the call before being read.
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut stat) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(u64::from(stat.f_bavail).saturating_mul(u64::from(stat.f_frsize)))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    /// Bytes per second over the last moments; 0 until known.
    pub speed: u64,
    pub source: Option<String>,
    /// Checking what an earlier attempt left, before asking for the rest.
    pub verifying: bool,
    /// Trying each source, to take the fastest.
    pub testing: bool,
}

#[derive(Debug)]
pub enum Outcome {
    Finished(PathBuf),
    Cancelled,
}

/// A client for one source, through the proxy the user chose (see [`net`]). A source marked direct skips the
/// system's proxy, as a mirror in China is faster without it.
fn agent(url: &str, direct: bool) -> ureq::Agent {
    net::agent_for(url, direct, Duration::from_secs(20)).timeout_read(STALL).build()
}

/// How sources are measured and when a download moves to another one. One set is used; tests shorten it.
#[derive(Clone, Copy, Debug)]
struct Pace {
    /// The most a probe reads, and how long it may read after its first byte.
    probe_bytes: u64,
    probe_time: Duration,
    /// How much of the file the ranking weighs a source's start against its speed for: past this, speed is
    /// all that matters.
    horizon: u64,
    /// How long a source must have been sending before its speed is judged against the others'.
    judge_after: Duration,
    /// How many times faster another source must be to move to it, and how much must be left to be worth it.
    factor: u64,
    min_left: u64,
    /// The most moves in one file, so a network that keeps changing cannot make it flap for ever.
    max_moves: usize,
}

const PACE: Pace = Pace {
    probe_bytes: 8 << 20,
    probe_time: Duration::from_secs(3),
    horizon: 64 << 20,
    judge_after: Duration::from_secs(6),
    factor: 3,
    min_left: 16 << 20,
    max_moves: 4,
};

/// What a probe of a source found: how long until its first byte, and how fast it sent after that.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Probe {
    start: Duration,
    /// Bytes a second after the first byte; 0 if it sent too little to tell.
    speed: u64,
}

impl Probe {
    /// How long `bytes` would take from this source, a new connection included.
    fn eta(&self, bytes: u64) -> Duration {
        if self.speed == 0 {
            return Duration::MAX;
        }
        self.start.saturating_add(Duration::from_secs_f64(bytes as f64 / self.speed as f64))
    }
}

/// Ask a source for a little of the file from `from` on and time it. The time to the first byte (connection,
/// TLS, and ModelScope's redirect to its CDN) is kept apart from the speed after it. Timing a short read from
/// the request, as before, measured mostly the start: a source that answers at once but sends slowly looked
/// faster than one a redirect away that then sends 70 times faster.
fn probe(source: &Source, from: u64, pace: &Pace, cancel: &AtomicBool) -> Option<Probe> {
    let asked = Instant::now();
    let agent = net::agent_for(&source.url, source.direct, pace.probe_time).timeout(pace.probe_time * 3).build();
    let response = agent.get(&source.url).set("Range", &format!("bytes={from}-{}", from + pace.probe_bytes - 1)).call().ok()?;
    let mut reader = response.into_reader().take(pace.probe_bytes);
    let mut buffer = vec![0; 64 * 1024];
    // The first read often comes out of what the connection already holds, so the speed is timed after it.
    match reader.read(&mut buffer) {
        Ok(0) | Err(_) => return None,
        Ok(_) => {}
    }
    let (start, timed) = (asked.elapsed(), Instant::now());
    let (mut got, mut ended) = (0_u64, false);
    while timed.elapsed() < pace.probe_time && !cancel.load(Ordering::Relaxed) {
        match reader.read(&mut buffer) {
            Ok(0) => {
                ended = true;
                break;
            }
            Err(_) => break,
            Ok(n) => got += n as u64,
        }
    }
    let speed = match got {
        // All it was asked for came in the first read: as fast as can be told.
        0 if ended => u64::MAX,
        0 => 0,
        _ => (got as f64 / timed.elapsed().as_secs_f64().max(0.001)) as u64,
    };
    Some(Probe { start, speed })
}

/// The order to try probed sources in, by how soon each would bring the next `min(left, horizon)` bytes: the
/// start counts for a small file, the speed for a large one. Stable, so sources equally good, or all failing,
/// keep the catalog's order; one that failed goes last.
fn rank(probes: &[Option<Probe>], left: u64, pace: &Pace) -> Vec<usize> {
    let mut order: Vec<usize> = (0..probes.len()).collect();
    let bytes = left.min(pace.horizon);
    order.sort_by_key(|&i| probes[i].map_or(Duration::MAX, |p| p.eta(bytes)));
    order
}

/// Another source to move to in the middle of a file, if one was measured `pace.factor` times faster than the
/// one sending now and enough is left for the move to pay. `speeds` holds what each source was measured at, 0
/// if unknown; `current` is the one sending, at `now` bytes a second.
fn move_to(current: usize, now: u64, speeds: &[u64], left: u64, pace: &Pace) -> Option<usize> {
    if left < pace.min_left {
        return None;
    }
    let (best, speed) = speeds.iter().copied().enumerate().filter(|&(i, _)| i != current).max_by_key(|&(_, s)| s)?;
    (speed > now.saturating_mul(pace.factor)).then_some(best)
}

/// The sources in the order to try them, each with the speed it was measured at (0 where not measured): the
/// preferred ones best first, then the fallbacks in the catalog's order. Each preferred source is asked at once
/// for a little of the file from `from` on, through the proxy it would download through. One that fails goes
/// after the other preferred ones, still tried if they drop. Fallbacks are never asked until then: Hugging Face
/// is slow or out of reach where the mirror and ModelScope are not.
fn fastest_first(sources: &[Source], from: u64, left: u64, pace: &Pace, cancel: &AtomicBool) -> Vec<(usize, u64)> {
    let (preferred, fallbacks): (Vec<usize>, Vec<usize>) = (0..sources.len()).partition(|&i| sources[i].preferred);
    if preferred.len() < 2 {
        return preferred.into_iter().chain(fallbacks).map(|i| (i, 0)).collect();
    }
    let probes: Vec<Option<Probe>> = std::thread::scope(|scope| {
        let running: Vec<_> = preferred.iter().map(|&i| scope.spawn(move || probe(&sources[i], from, pace, cancel))).collect();
        running.into_iter().map(|p| p.join().ok().flatten()).collect()
    });
    rank(&probes, left, pace).into_iter().map(|k| (preferred[k], probes[k].map_or(0, |p| p.speed))).chain(fallbacks.into_iter().map(|i| (i, 0))).collect()
}

/// Keep `dir` out of the iPad's backups, to iCloud or a computer: models are gigabytes that can be downloaded again,
/// and Apple asks apps not to back such files up. Elsewhere it does nothing.
pub fn exclude_from_backup(dir: &Path) -> Result<()> {
    #[cfg(target_os = "ios")]
    {
        use std::ffi::c_void;
        type Ref = *const c_void;
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            static kCFAllocatorDefault: Ref;
            static kCFBooleanTrue: Ref;
            static kCFURLIsExcludedFromBackupKey: Ref;
            fn CFURLCreateFromFileSystemRepresentation(allocator: Ref, path: *const u8, length: isize, is_directory: u8) -> Ref;
            fn CFURLSetResourcePropertyForKey(url: Ref, key: Ref, value: Ref, error: *mut Ref) -> u8;
            fn CFRelease(object: Ref);
        }
        let path = dir.as_os_str().as_bytes();
        // SAFETY: the path is valid for its length; the URL is released once used, and no error object is asked for.
        let done = unsafe {
            let url = CFURLCreateFromFileSystemRepresentation(kCFAllocatorDefault, path.as_ptr(), path.len() as isize, 1);
            if url.is_null() {
                bail!("{} is not a path the system takes", dir.display());
            }
            let done = CFURLSetResourcePropertyForKey(url, kCFURLIsExcludedFromBackupKey, kCFBooleanTrue, std::ptr::null_mut());
            CFRelease(url);
            done
        };
        if done == 0 {
            bail!("could not keep {} out of backups", dir.display());
        }
    }
    #[cfg(not(target_os = "ios"))]
    let _ = dir;
    Ok(())
}

/// Download a model, resuming anything left by an earlier attempt. `report` runs a few times a second.
pub fn download(model: &Model, dir: &Path, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<Outcome> {
    download_keeping(model, dir, SPACE_MARGIN, cancel, report)
}

/// [`download`], leaving `margin` bytes free on the disk afterwards. `model.file` may be a path under `dir`, as a
/// voice pack's files are (`sense-voice/model.int8.onnx`).
pub fn download_keeping(model: &Model, dir: &Path, margin: u64, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<Outcome> {
    download_paced(model, dir, margin, &PACE, false, cancel, report)
}

/// Like [`download_keeping`], but always downloads and verifies the new file into `.part` before
/// replacing an existing file at `dir/model.file`, keeping the working copy intact on cancel or error.
pub fn download_replacing(model: &Model, dir: &Path, margin: u64, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<Outcome> {
    download_paced(model, dir, margin, &PACE, true, cancel, report)
}

fn download_paced(model: &Model, dir: &Path, margin: u64, pace: &Pace, replace: bool, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<Outcome> {
    let path = dir.join(&model.file);
    if !replace && present(&path) {
        return Ok(Outcome::Finished(path));
    }
    // An empty file in its place is downloaded over.
    if !replace && path.is_file() {
        fs::remove_file(&path).with_context(|| format!("removing the empty {}", path.display()))?;
    }
    let folder = path.parent().unwrap_or(dir);
    fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    // Whatever is downloaded into it, and the unfinished part too.
    if let Err(e) = exclude_from_backup(dir) {
        eprintln!("{e:#}");
    }
    let part = part_of(&path);

    // Resuming means hashing what is already there, so a large leftover takes a moment.
    let mut hasher = Sha256::new();
    let mut have = 0_u64;
    if let Ok(mut file) = File::open(&part) {
        report(Progress { done: 0, total: model.size, speed: 0, source: None, verifying: true, testing: false });
        let mut buffer = vec![0; CHUNK];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(Outcome::Cancelled);
            }
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            have += n as u64;
        }
    }
    if have > model.size {
        fs::remove_file(&part)?;
        hasher = Sha256::new();
        have = 0;
    }
    let needed = (model.size - have) + margin;
    let free = free_space(dir)?;
    if needed > free {
        let gb = |n: u64| n as f64 / 1e9;
        bail!("Not enough disk space for {}: it needs {:.1} GB and {:.1} GB is free.", model.label, gb(needed), gb(free));
    }

    let mut failure = anyhow!("all download sources failed");
    let mut buffer = vec![0; CHUNK];
    // Every start, a resumed one too, races the sources first: which is fastest changes with the network and
    // the proxy. The one taken is then watched, and the download moves on, keeping what arrived, to another
    // measured much faster.
    let mut queue = std::collections::VecDeque::new();
    let mut speeds = vec![0_u64; model.sources.len()];
    if have < model.size {
        if model.sources.iter().filter(|s| s.preferred).count() > 1 {
            report(Progress { done: have, total: model.size, speed: 0, source: None, verifying: false, testing: true });
        }
        for (i, speed) in fastest_first(&model.sources, have, model.size - have, pace, cancel) {
            queue.push_back(i);
            speeds[i] = speed;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok(Outcome::Cancelled);
    }
    let mut moves = 0;
    while let Some(i) = queue.pop_front() {
        if have >= model.size {
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            return Ok(Outcome::Cancelled);
        }
        let source = &model.sources[i];
        report(Progress { done: have, total: model.size, speed: 0, source: Some(source.name.clone()), verifying: false, testing: false });
        let mut request = agent(&source.url, source.direct).get(&source.url);
        if have > 0 {
            request = request.set("Range", &format!("bytes={have}-"));
        }
        let response = match request.call() {
            Ok(response) => response,
            Err(e) => {
                failure = anyhow!("{}: {e}", source.name);
                continue;
            }
        };
        // A source that ignores the range sends the whole file, so start over from it.
        let append = have > 0 && response.status() == 206;
        if have > 0 && !append {
            hasher = Sha256::new();
            have = 0;
        }
        let mut file = OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(&part).with_context(|| format!("writing {}", part.display()))?;
        let mut reader = response.into_reader();
        let (mut last_report, mut window_start, mut window_bytes, mut speed) = (Instant::now(), Instant::now(), 0_u64, 0_u64);
        let (began, mut sent) = (Instant::now(), 0_u64);
        loop {
            if cancel.load(Ordering::Relaxed) {
                file.flush()?;
                return Ok(Outcome::Cancelled);
            }
            let n = match reader.read(&mut buffer) {
                Ok(n) => n,
                // Keep what arrived and let the next source continue from there.
                Err(e) => {
                    failure = anyhow!("{}: {e}", source.name);
                    break;
                }
            };
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n]).with_context(|| format!("writing {}", part.display()))?;
            hasher.update(&buffer[..n]);
            have += n as u64;
            sent += n as u64;
            window_bytes += n as u64;
            if window_start.elapsed() >= Duration::from_secs(1) {
                speed = (window_bytes as f64 / window_start.elapsed().as_secs_f64()) as u64;
                window_start = Instant::now();
                window_bytes = 0;
                // Judged on all it sent since it was asked, not on one second's burst or lull.
                if began.elapsed() >= pace.judge_after && moves < pace.max_moves {
                    speeds[i] = (sent as f64 / began.elapsed().as_secs_f64()) as u64;
                    if let Some(next) = move_to(i, speeds[i], &speeds, model.size - have.min(model.size), pace) {
                        // The faster one next, asked from here on; this one stays right behind it, should it fail.
                        queue.retain(|&k| k != next);
                        queue.push_front(i);
                        queue.push_front(next);
                        moves += 1;
                        break;
                    }
                }
            }
            if last_report.elapsed() >= Duration::from_millis(200) {
                last_report = Instant::now();
                report(Progress { done: have, total: model.size, speed, source: Some(source.name.clone()), verifying: false, testing: false });
            }
        }
        file.sync_all()?;
    }
    if have < model.size {
        return Err(failure.context(format!("{} stopped at {have} of {} bytes; the next attempt continues from there", model.label, model.size)));
    }
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if have != model.size || actual != model.sha256 {
        // Bad data must not be resumed from, or every retry would fail the same way.
        fs::remove_file(&part)?;
        bail!("{} failed verification and was discarded. Please try again.", model.label);
    }
    if replace && path.is_file() {
        #[cfg(windows)]
        let _ = fs::remove_file(&path);
    }
    fs::rename(&part, &path).with_context(|| format!("finishing {}", path.display()))?;
    Ok(Outcome::Finished(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicU32;
    use std::sync::{Arc, Mutex};

    static NEXT: AtomicU32 = AtomicU32::new(0);

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("alcyo-models-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// How the test server treats a request.
    #[derive(Clone, Copy)]
    enum Behaviour {
        Honest,
        /// Answers with the whole file even when asked for a range.
        IgnoresRange,
        /// Cuts the connection after this many bytes of the body.
        Breaks(usize),
        Missing,
        /// Sends slowly: a short pause after every 16 KB.
        Slow,
        /// Answers late, then sends at full speed: a source a redirect away.
        Late,
        /// Sends this many bytes at full speed, then slowly: a source whose first burst flatters it.
        Throttled(usize),
    }

    /// The pace for tests: short probes, and no moving midway unless a test turns it on.
    const QUICK: Pace = Pace {
        probe_bytes: 128 * 1024,
        probe_time: Duration::from_millis(300),
        horizon: 64 * 1024,
        judge_after: Duration::from_millis(500),
        factor: 3,
        min_left: 0,
        max_moves: 0,
    };

    fn serve(body: Vec<u8>, behaviour: Behaviour) -> (String, Arc<Mutex<Vec<Option<usize>>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(vec![]));
        let seen = ranges.clone();
        let body = Arc::new(body);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (body, seen) = (body.clone(), seen.clone());
                std::thread::spawn(move || answer(stream, &body, behaviour, &seen));
            }
        });
        (url, ranges)
    }

    fn answer(mut stream: TcpStream, body: &[u8], behaviour: Behaviour, seen: &Mutex<Vec<Option<usize>>>) {
        let mut range = None;
        let reader = BufReader::new(stream.try_clone().unwrap());
        for line in reader.lines().map_while(Result::ok) {
            if line.is_empty() {
                break;
            }
            if let Some(v) = line.to_lowercase().strip_prefix("range: bytes=") {
                range = v.split('-').next().and_then(|from| from.parse::<usize>().ok());
            }
        }
        seen.lock().unwrap().push(range);
        let (status, slice) = match (behaviour, range) {
            (Behaviour::Missing, _) => ("404 Not Found", &body[..0]),
            (Behaviour::Honest | Behaviour::Breaks(_) | Behaviour::Slow | Behaviour::Late | Behaviour::Throttled(_), Some(from)) => ("206 Partial Content", &body[from..]),
            _ => ("200 OK", body),
        };
        if let Behaviour::Late = behaviour {
            std::thread::sleep(Duration::from_millis(250));
        }
        let header = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", slice.len());
        if stream.write_all(header.as_bytes()).is_err() {
            return;
        }
        let mut sent = if let Behaviour::Breaks(n) = behaviour { &slice[..n.min(slice.len())] } else { slice };
        if let Behaviour::Throttled(n) = behaviour {
            let (burst, rest) = sent.split_at(n.min(sent.len()));
            if stream.write_all(burst).is_err() {
                return;
            }
            sent = rest;
        }
        if let Behaviour::Slow | Behaviour::Throttled(_) = behaviour {
            for chunk in sent.chunks(16 * 1024) {
                if stream.write_all(chunk).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            return;
        }
        let _ = stream.write_all(sent);
    }

    fn model(body: &[u8], urls: &[&str]) -> Model {
        Model {
            id: "test",
            label: "Test",
            file: "model.gguf".into(),
            size: body.len() as u64,
            sha256: Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect(),
            note: None,
            sources: urls.iter().enumerate().map(|(i, u)| Source { name: format!("source {i}"), url: (*u).to_string(), direct: true, preferred: true }).collect(),
        }
    }

    fn body() -> Vec<u8> {
        (0..3_000_000_u32).map(|i| (i % 251) as u8).collect()
    }

    fn fetch(m: &Model, dir: &Path) -> Result<Outcome> {
        download_paced(m, dir, SPACE_MARGIN, &QUICK, false, &AtomicBool::new(false), &mut |_| {})
    }

    /// The URLs in the order `fastest_first` puts them.
    fn order(m: &Model, from: u64) -> Vec<&str> {
        let left = m.size - from;
        fastest_first(&m.sources, from, left, &QUICK, &AtomicBool::new(false)).into_iter().map(|(i, _)| m.sources[i].url.as_str()).collect()
    }

    fn probed(start_ms: u64, speed: u64) -> Option<Probe> {
        Some(Probe { start: Duration::from_millis(start_ms), speed })
    }

    #[test]
    fn a_source_that_starts_late_but_sends_fast_wins_a_large_file() {
        // As measured from mainland China: the mirror answers at once and sends 0.5 MB/s; ModelScope takes a
        // redirect to its CDN, then sends 35 MB/s. Timing 1 MB from the request picked the mirror.
        let (mirror, modelscope) = (probed(200, 500_000), probed(1_500, 35_000_000));
        let probes = [mirror, modelscope, None];
        assert_eq!(rank(&probes, 239_000_000, &PACE), [1, 0, 2], "a voice model: ModelScope, the failed one last");
        assert_eq!(rank(&probes, 300_000, &PACE), [0, 1, 2], "a small file: the quicker start wins");
        // Equally good keeps the catalog's order; one that sent too little to tell goes after one that did.
        assert_eq!(rank(&[probed(100, 1_000_000), probed(100, 1_000_000)], 1 << 30, &PACE), [0, 1]);
        assert_eq!(rank(&[probed(10, 0), probed(900, 10_000)], 1 << 30, &PACE), [1, 0]);
        assert_eq!(rank(&[probed(10, u64::MAX), probed(5, 10_000_000)], 1 << 20, &PACE), [0, 1], "all of it at once");
    }

    #[test]
    fn a_download_moves_only_to_a_source_much_faster_with_enough_left() {
        let speeds = [500_000, 35_000_000, 0];
        assert_eq!(move_to(0, 500_000, &speeds, 200 << 20, &PACE), Some(1), "the mirror crawls, ModelScope was measured fast");
        assert_eq!(move_to(0, 500_000, &speeds, 1 << 20, &PACE), None, "not for the last megabyte");
        assert_eq!(move_to(1, 35_000_000, &speeds, 200 << 20, &PACE), None, "never to a slower one");
        assert_eq!(move_to(0, 15_000_000, &speeds, 200 << 20, &PACE), None, "twice as fast is not worth a new connection");
        assert_eq!(move_to(0, 500_000, &[500_000, 0, 0], 200 << 20, &PACE), None, "nothing else measured");
        assert_eq!(move_to(2, 100, &[0, 0, 0], 200 << 20, &PACE), None);
    }

    #[test]
    fn a_source_whose_first_burst_flatters_it_is_left_midway_keeping_what_arrived() {
        let data = body();
        // Fast for its first 256 KB and so ranked first, then 0.8 MB/s.
        let (throttled, throttled_ranges) = serve(data.clone(), Behaviour::Throttled(256 * 1024));
        let (late, late_ranges) = serve(data.clone(), Behaviour::Late);
        let m = model(&data, &[&late, &throttled]);
        assert_eq!(order(&m, 0), [throttled.as_str(), late.as_str()], "the quicker start ranks first for a short horizon");
        let dir = Dir::new();
        let pace = Pace { max_moves: 4, ..QUICK };
        let started = Instant::now();
        let mut names: Vec<String> = vec![];
        download_paced(&m, &dir.0, SPACE_MARGIN, &pace, false, &AtomicBool::new(false), &mut |p| {
            if let Some(name) = p.source {
                if names.last() != Some(&name) {
                    names.push(name);
                }
            }
        })
        .unwrap();
        assert_eq!(fs::read(dir.0.join(&m.file)).unwrap(), data, "verified whole after the move");
        assert_eq!(names, ["source 1", "source 0"], "moved once, to the fast one");
        let resumed = late_ranges.lock().unwrap().last().copied().flatten().unwrap();
        assert!(resumed > 256 * 1024, "the fast one carries on from where the slow one was, not from the start: {resumed}");
        assert_eq!(throttled_ranges.lock().unwrap().len(), 3, "probed twice, then downloaded from once");
        assert!(started.elapsed() < Duration::from_secs(3), "3 MB at 0.8 MB/s would take 4 s: {:?}", started.elapsed());
    }

    #[test]
    fn the_fastest_source_is_tried_first_from_where_a_download_stands() {
        let data = body();
        let (slow, slow_ranges) = serve(data.clone(), Behaviour::Slow);
        let (fast, fast_ranges) = serve(data.clone(), Behaviour::Honest);
        let (gone, _) = serve(data.clone(), Behaviour::Missing);
        let m = model(&data, &[&gone, &slow, &fast]);
        assert_eq!(order(&m, 500_000), [fast.as_str(), slow.as_str(), gone.as_str()], "fastest first, a missing one last");
        assert_eq!(*fast_ranges.lock().unwrap(), [Some(500_000)], "asked from where the download stands");
        assert_eq!(*slow_ranges.lock().unwrap(), [Some(500_000)]);
        // A download asks the fast one for the file after trying them all, the slow one never again.
        let dir = Dir::new();
        fetch(&m, &dir.0).unwrap();
        assert_eq!(fast_ranges.lock().unwrap().len(), 3, "tried twice, then the download");
        assert_eq!(slow_ranges.lock().unwrap().len(), 2, "only tried");
        assert_eq!(fs::read(dir.0.join(&m.file)).unwrap(), data);
    }

    #[test]
    fn fallbacks_are_never_raced_and_come_after_the_preferred_sources() {
        let data = body();
        let (slow, _) = serve(data.clone(), Behaviour::Slow);
        let (fast, fast_ranges) = serve(data.clone(), Behaviour::Honest);
        let (fallback, fallback_ranges) = serve(data.clone(), Behaviour::Honest);
        let mut m = model(&data, &[&fallback, &slow, &fast]);
        m.sources[0].preferred = false;
        assert_eq!(order(&m, 0), [fast.as_str(), slow.as_str(), fallback.as_str()]);
        assert!(fallback_ranges.lock().unwrap().is_empty(), "a fallback is not asked while a preferred source works");
        // With one preferred source there is nothing to race: it goes first, asked only for the download.
        m.sources[1].preferred = false;
        let dir = Dir::new();
        let before = fast_ranges.lock().unwrap().len();
        fetch(&m, &dir.0).unwrap();
        assert_eq!(fast_ranges.lock().unwrap().len(), before + 1);
        assert!(fallback_ranges.lock().unwrap().is_empty());
    }

    #[test]
    fn every_file_is_on_the_mirror_first_and_modelscope_races_it() {
        let all: Vec<Model> = catalog().into_iter().flat_map(|m| [vision_for(&m.file), Some(m)]).flatten().chain([embedding()]).collect();
        for m in &all {
            let names: Vec<(&str, bool)> = m.sources.iter().map(|s| (s.name.as_str(), s.preferred)).collect();
            assert_eq!(names, [("Alcyo", true), ("ModelScope", true), ("hf-mirror", false), ("Hugging Face", false)], "{}", m.id);
            assert!(m.sources[0].url.starts_with(&format!("{MIRROR}/")), "{}", m.sources[0].url);
            assert!(m.sources[0].url.ends_with(&format!("/{}/{}", &m.sha256[..16], m.file)), "{}", m.sources[0].url);
        }
        assert_eq!(mirror_key("board", &catalog()[0].sha256, &catalog()[0].file), "board/3605803b982cb64a/Qwen3-4B-Instruct-2507-Q4_K_M.gguf");
    }

    #[test]
    fn a_download_arrives_verified_under_its_real_name() {
        let (dir, data) = (Dir::new(), body());
        let (url, _) = serve(data.clone(), Behaviour::Honest);
        let m = model(&data, &[&url]);
        let Outcome::Finished(path) = fetch(&m, &dir.0).unwrap() else { panic!("cancelled") };
        assert_eq!(fs::read(&path).unwrap(), data);
        assert!(!part_of(&path).exists());
        assert!(installed(&m, &dir.0));
    }

    #[test]
    fn a_leftover_resumes_with_a_range_request() {
        let (dir, data) = (Dir::new(), body());
        let m = model(&data, &[]);
        fs::write(part_of(&dir.0.join(&m.file)), &data[..1_000_000]).unwrap();
        let (url, ranges) = serve(data.clone(), Behaviour::Honest);
        let m = model(&data, &[&url]);
        fetch(&m, &dir.0).unwrap();
        assert_eq!(*ranges.lock().unwrap(), [Some(1_000_000)]);
        assert_eq!(fs::read(dir.0.join(&m.file)).unwrap(), data);
    }

    #[test]
    fn an_empty_model_file_is_not_installed_and_is_downloaded_over() {
        let (dir, data) = (Dir::new(), body());
        let catalogued = catalog()[0].clone();
        fs::write(dir.0.join(&catalogued.file), b"").unwrap();
        select(&catalogued, &dir.0).unwrap();
        assert!(!installed(&catalogued, &dir.0), "empty: not installed");
        assert_eq!(current(&dir.0), None, "nor in use, chosen or not");
        // Anything in it, a custom or a broken file alike, still counts: only the length is looked at.
        fs::write(dir.0.join(&catalogued.file), b"0123456789").unwrap();
        assert!(installed(&catalogued, &dir.0));
        assert_eq!(current(&dir.0), Some(dir.0.join(&catalogued.file)));
        // An empty file in the way is replaced by the download.
        let (url, _) = serve(data.clone(), Behaviour::Honest);
        let m = model(&data, &[&url]);
        fs::write(dir.0.join(&m.file), b"").unwrap();
        fetch(&m, &dir.0).unwrap();
        assert_eq!(fs::read(dir.0.join(&m.file)).unwrap(), data);
    }

    #[test]
    fn a_source_ignoring_the_range_starts_the_file_over() {
        let (dir, data) = (Dir::new(), body());
        let m = model(&data, &[]);
        fs::write(part_of(&dir.0.join(&m.file)), &data[..1_000_000]).unwrap();
        let (url, _) = serve(data.clone(), Behaviour::IgnoresRange);
        let m = model(&data, &[&url]);
        fetch(&m, &dir.0).unwrap();
        assert_eq!(fs::read(dir.0.join(&m.file)).unwrap(), data);
    }

    #[test]
    fn a_broken_source_hands_over_to_the_next_keeping_what_arrived() {
        let (dir, data) = (Dir::new(), body());
        // The one that breaks is the faster, so it is tried first.
        let (bad, _) = serve(data.clone(), Behaviour::Breaks(1_500_000));
        let (good, ranges) = serve(data.clone(), Behaviour::Slow);
        let m = model(&data, &[&bad, &good]);
        fetch(&m, &dir.0).unwrap();
        let asked = ranges.lock().unwrap().last().copied().flatten().unwrap();
        assert!(asked > 0, "the next source must continue, not restart");
        assert_eq!(fs::read(dir.0.join(&m.file)).unwrap(), data);
    }

    #[test]
    fn a_missing_source_is_skipped() {
        let (dir, data) = (Dir::new(), body());
        let (bad, _) = serve(vec![], Behaviour::Missing);
        let (good, _) = serve(data.clone(), Behaviour::Honest);
        fetch(&model(&data, &[&bad, &good]), &dir.0).unwrap();
        assert!(dir.0.join("model.gguf").is_file());
    }

    #[test]
    fn when_every_source_fails_the_progress_is_kept_and_the_error_says_so() {
        let (dir, data) = (Dir::new(), body());
        let (bad, _) = serve(data.clone(), Behaviour::Breaks(1_000_000));
        let m = model(&data, &[&bad]);
        let error = fetch(&m, &dir.0).unwrap_err();
        assert!(format!("{error:#}").contains("continues"), "{error:#}");
        let part = part_of(&dir.0.join(&m.file));
        assert!(fs::metadata(&part).unwrap().len() >= 1_000_000);
        assert!(!dir.0.join(&m.file).exists());
    }

    #[test]
    fn corrupt_data_is_discarded_never_installed() {
        let (dir, data) = (Dir::new(), body());
        let mut wrong = data.clone();
        wrong[100] ^= 0xff;
        let (url, _) = serve(wrong, Behaviour::Honest);
        let m = model(&data, &[&url]);
        assert!(fetch(&m, &dir.0).is_err());
        assert!(!dir.0.join(&m.file).exists());
        assert!(!part_of(&dir.0.join(&m.file)).exists(), "a bad leftover would poison every retry");
    }

    #[test]
    fn cancelling_keeps_what_arrived_for_later() {
        let (dir, data) = (Dir::new(), body());
        let (url, _) = serve(data.clone(), Behaviour::Honest);
        let m = model(&data, &[&url]);
        let cancel = AtomicBool::new(true);
        assert!(matches!(download(&m, &dir.0, &cancel, &mut |_| {}).unwrap(), Outcome::Cancelled));
        assert!(!dir.0.join(&m.file).exists());
        fetch(&m, &dir.0).unwrap();
        assert_eq!(fs::read(dir.0.join(&m.file)).unwrap(), data);
    }

    #[test]
    fn not_enough_disk_space_is_said_before_downloading() {
        let (dir, data) = (Dir::new(), body());
        let (url, ranges) = serve(data.clone(), Behaviour::Honest);
        let mut m = model(&data, &[&url]);
        m.size = u64::MAX / 4;
        let error = fetch(&m, &dir.0).unwrap_err();
        assert!(error.to_string().contains("disk space"), "{error}");
        assert!(ranges.lock().unwrap().is_empty(), "nothing should be fetched");
    }

    #[test]
    fn the_choice_of_model_follows_the_file_then_what_is_present() {
        let dir = Dir::new();
        assert_eq!(current(&dir.0), None);
        let models = catalog();
        fs::write(dir.0.join(&models[1].file), b"x").unwrap();
        assert_eq!(current(&dir.0), Some(dir.0.join(&models[1].file)));
        fs::write(dir.0.join(&models[0].file), b"x").unwrap();
        assert_eq!(current(&dir.0), Some(dir.0.join(&models[0].file)));
        select(&models[1], &dir.0).unwrap();
        assert_eq!(current(&dir.0), Some(dir.0.join(&models[1].file)));
    }

    #[test]
    fn the_recommended_model_draws_the_best_boards() {
        // Qwen3-4B draws the best boards of the small models (#306); Qwen3.5-4B is there for reading images.
        assert_eq!(recommended(), "qwen3-4b-2507");
    }

    #[test]
    fn a_saved_choice_of_the_dropped_9b_falls_back_to_the_default() {
        let dir = Dir::new();
        fs::write(dir.0.join("Qwen3.5-9B-Q4_K_M.gguf"), b"x").unwrap();
        fs::write(dir.0.join(SELECTED), "Qwen3.5-9B-Q4_K_M.gguf").unwrap();
        assert_eq!(current(&dir.0), None, "the 9B file left on disk is not used");
        fs::write(dir.0.join(&catalog()[0].file), b"x").unwrap();
        assert_eq!(current(&dir.0), Some(dir.0.join(&catalog()[0].file)));
        assert!(vision_for("Qwen3.5-9B-Q4_K_M.gguf").is_none());
    }

    #[test]
    fn a_choice_no_longer_listed_falls_back_to_the_catalog() {
        let dir = Dir::new();
        let models = catalog();
        fs::write(dir.0.join("Retired-1B-Q4_K_M.gguf"), b"x").unwrap();
        fs::write(dir.0.join(SELECTED), "Retired-1B-Q4_K_M.gguf").unwrap();
        assert_eq!(current(&dir.0), None);
        fs::write(dir.0.join(&models[1].file), b"x").unwrap();
        assert_eq!(current(&dir.0), Some(dir.0.join(&models[1].file)));
    }

    #[test]
    fn the_search_model_is_an_add_on_and_never_a_board_model() {
        let m = embedding();
        assert!(m.sources.iter().any(|s| s.url.starts_with("https://modelscope.cn/models/ggml-org/embeddinggemma-300M-GGUF/resolve/master/")));
        assert!(catalog().iter().all(|c| c.file != m.file));
    }

    #[test]
    fn only_models_that_can_see_have_a_vision_add_on() {
        let has = |id: &str| vision_for(&catalog().into_iter().find(|m| m.id == id).unwrap().file).is_some();
        assert!(has("qwen3.5-4b"));
        assert!(!has("qwen3-4b-2507"), "Qwen3-4B reads no images");
    }

    #[test]
    fn every_download_has_its_own_file_name() {
        let mut names: Vec<String> = catalog().into_iter().flat_map(|m| [vision_for(&m.file).map(|v| v.file), Some(m.file)]).flatten().collect();
        let total = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), total);
    }

    #[test]
    fn replacing_a_file_preserves_the_existing_copy_on_failure_and_replaces_on_success() {
        let dir = Dir::new();
        let old = b"working-old-version";
        let fresh = b"verified-new-version-payload".to_vec();
        let (bad_url, _) = serve(fresh.clone(), Behaviour::Missing);
        let bad_model = model(&fresh, &[&bad_url]);
        let target = dir.0.join(&bad_model.file);
        fs::write(&target, old).unwrap();
        let cancel = AtomicBool::new(false);
        assert!(download_paced(&bad_model, &dir.0, 0, &QUICK, true, &cancel, &mut |_| {}).is_err());
        assert_eq!(fs::read(&target).unwrap(), old, "failed update must leave existing file intact");

        let (good_url, _) = serve(fresh.clone(), Behaviour::Honest);
        let good_model = model(&fresh, &[&good_url]);
        let cancelled = AtomicBool::new(true);
        assert!(matches!(download_paced(&good_model, &dir.0, 0, &QUICK, true, &cancelled, &mut |_| {}), Ok(Outcome::Cancelled)));
        assert_eq!(fs::read(&target).unwrap(), old, "cancelled update must leave existing file intact");

        let outcome = download_paced(&good_model, &dir.0, 0, &QUICK, true, &cancel, &mut |_| {}).unwrap();
        assert!(matches!(outcome, Outcome::Finished(_)));
        assert_eq!(fs::read(&target).unwrap(), fresh, "verified update replaces existing file");
    }
}
