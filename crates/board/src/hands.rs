//! Hands written in a font: a character as the font draws it, its outline filled, so its strokes keep their weight
//! and its counters (中, 口, 回) stay open, where the stroke data is a line of one pen along each stroke's middle.
//!
//! Four Chinese and two English fonts under the SIL Open Font License are built into the program with the `hands`
//! feature (assets/fonts/hands, their licenses in assets/licenses/hand-*-OFL.txt). Five more may be on a device,
//! brought in from its own files in Settings: they are not ours to give, so none of them, nor anything made from
//! them, is in the program, and each is known only by its file's digest (`Face::local`). Each is read the first time
//! it is wanted and kept for the rest of the run; the program's own are read where they lie, never copied.
//!
//! A character's outline is one closed polygon: each of the font's contours closed, and joined from the first
//! contour's first point and back along the same line, which keeps each contour's direction. Filled by the nonzero
//! rule, as everything on the board is, the two passes of each join cancel out and a counter stays open, so every
//! surface that fills a stroke's outline fills one of these the same way.

// Without the `hands` feature no font is read, and what reads one is left unused.
#![cfg_attr(not(feature = "hands"), allow(dead_code))]

use crate::glyphs::Pt;
use std::path::PathBuf;

/// A font a hand can be written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// 志莽行书 (Zhi Mang Xing): a running hand. The default for Chinese.
    ZhiMang,
    /// 悠哉手写体 (Yozai), from which Shouji's strokes were traced.
    Yozai,
    /// 霞鹜文楷 (LXGW WenKai): a regular hand, the most characters.
    WenKai,
    /// 霞鹜漫黑 (LXGW Marker Gothic): as with a marker.
    MarkerGothic,
    /// Kalam, for English and other Latin letters.
    Kalam,
    /// Patrick Hand, for English and other Latin letters.
    PatrickHand,
    /// The five that can be brought in from a device's own files only.
    LiGuofu,
    ShenyunYingzi,
    Qingye,
    Huayang,
    Yunyan,
}

/// A font that can only be brought in from a device's own files: the one file it is taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    /// The file's SHA-256, in hex.
    pub sha256: &'static str,
    /// Its length in bytes.
    pub size: u64,
}

impl Face {
    pub const ALL: [Face; 11] = [
        Face::ZhiMang,
        Face::Yozai,
        Face::WenKai,
        Face::MarkerGothic,
        Face::Kalam,
        Face::PatrickHand,
        Face::LiGuofu,
        Face::ShenyunYingzi,
        Face::Qingye,
        Face::Huayang,
        Face::Yunyan,
    ];

    /// What Settings saves.
    pub fn slug(self) -> &'static str {
        match self {
            Face::ZhiMang => "zhimang",
            Face::Yozai => "yozai",
            Face::WenKai => "wenkai",
            Face::MarkerGothic => "marker",
            Face::Kalam => "kalam",
            Face::PatrickHand => "patrick",
            Face::LiGuofu => "liguofu",
            Face::ShenyunYingzi => "shenyun",
            Face::Qingye => "qingye",
            Face::Huayang => "huayang",
            Face::Yunyan => "yunyan",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Face> {
        Face::ALL.into_iter().find(|f| f.slug() == slug)
    }

    /// Its own name, as its makers give it: the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Face::ZhiMang => "志莽行书",
            Face::Yozai => "悠哉手写体",
            Face::WenKai => "霞鹜文楷",
            Face::MarkerGothic => "霞鹜漫黑",
            Face::Kalam => "Kalam",
            Face::PatrickHand => "Patrick Hand",
            Face::LiGuofu => "李国夫手写体",
            Face::ShenyunYingzi => "神韵英子楷书",
            Face::Qingye => "青叶手写体",
            Face::Huayang => "华阳手写体",
            Face::Yunyan => "云烟体",
        }
    }

    /// A font for Latin letters, where the others are for Chinese.
    pub fn latin(self) -> bool {
        matches!(self, Face::Kalam | Face::PatrickHand)
    }

    /// The Chinese fonts, in the order Settings offers them.
    pub fn chinese() -> impl Iterator<Item = Face> {
        Face::ALL.into_iter().filter(|f| !f.latin())
    }

    /// The one file a font that is not built in can be brought in from, by its digest and length (as recorded when
    /// the five were looked at, so no other file is ever taken for one of them); `None` for one that is built in.
    pub fn local(self) -> Option<Local> {
        let (sha256, size) = match self {
            Face::LiGuofu => ("990667a527a9a725607ce965e529199464e47236664137e653c96301039d05f3", 3_477_784),
            Face::ShenyunYingzi => ("76a8bb7e7e688e05738f1e61df17f01d29f4e2b019fb0260389c55af2ff92695", 2_999_624),
            Face::Qingye => ("f58d3ad88e108d70e9083490e32aad1284143f2c9fc1548407bfc8ac56c2383d", 3_031_176),
            Face::Huayang => ("41853afb5198204383548b1642b89259b5349de96d6cc53459bb27b6f8268233", 6_116_144),
            Face::Yunyan => ("e146e6618107248983db8dfe87be1e79ea21b2e3702f839bc5ae10329d84cbdf", 6_648_576),
            _ => return None,
        };
        Some(Local { sha256, size })
    }

    /// The local font a file of this length and digest is, if any.
    pub fn local_of(size: u64, sha256: &str) -> Option<Face> {
        Face::ALL.into_iter().find(|f| f.local().is_some_and(|l| l.size == size && l.sha256.eq_ignore_ascii_case(sha256)))
    }

    /// The file a local font is kept in, once brought in: in the folder given to [`set_local_dir`], by its slug.
    pub fn local_file(self) -> Option<PathBuf> {
        self.local()?;
        let dir = LOCAL_DIR.read().ok()?.clone()?;
        Some(dir.join(format!("{}.ttf", self.slug())))
    }

    /// Whether the font can be written in on this device: built into this program, or brought in here and not
    /// turned away. Only looked at, never read: Settings asks it of every font as it is shown.
    pub fn available(self) -> bool {
        self.here() == Here::Yes
    }

    /// How the font is on this device, as far as can be told without reading it: a local one brought in and read
    /// (or not yet asked for) is here; one whose copy was read and turned away, and has not changed since, is
    /// damaged, as is one of the wrong length; one with no copy is not brought in.
    pub fn here(self) -> Here {
        let Some(local) = self.local() else {
            return if cfg!(feature = "hands") { Here::Yes } else { Here::NotBroughtIn };
        };
        let Some(stamp) = self.local_file().and_then(|f| Stamp::of(&f)) else { return Here::NotBroughtIn };
        if !cfg!(feature = "hands") {
            return Here::NotBroughtIn;
        }
        if stamp.len != local.size || refused(self) == Some(stamp) {
            Here::Damaged
        } else {
            Here::Yes
        }
    }
}

/// How a font is on this device (`Face::here`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    Yes,
    /// One of the local fonts, with no copy brought in.
    NotBroughtIn,
    /// A local font whose copy is not the file it should be (changed, cut short, or put there by something else):
    /// it is not used, and can be brought in again.
    Damaged,
}

/// A copy of a font as last looked at: its length and when it was last changed. One turned away is not read again
/// until this changes or it is brought in again, so it is never hashed over and over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl Stamp {
    fn of(file: &std::path::Path) -> Option<Stamp> {
        let meta = std::fs::symlink_metadata(file).ok()?;
        Some(Stamp { len: meta.len(), modified: meta.modified().ok() })
    }
}

/// A local font as read in this run.
#[derive(Clone, Copy)]
enum Slot {
    Unread,
    Read(&'static Font),
    /// Read and turned away, its copy as it was then.
    Refused(Stamp),
}

/// Each local font's slot, by its place in `Face::ALL`.
static LOCAL: [std::sync::Mutex<Slot>; Face::ALL.len()] = [const { std::sync::Mutex::new(Slot::Unread) }; Face::ALL.len()];

/// The copy last turned away, if that is still how the font stands.
fn refused(face: Face) -> Option<Stamp> {
    match *LOCAL[face as usize].lock().ok()? {
        Slot::Refused(stamp) => Some(stamp),
        _ => None,
    }
}

/// Where the fonts brought in from a device's files are kept: a folder of the app's own data, which nothing else
/// writes to.
static LOCAL_DIR: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// Keep, and look for, the fonts brought in on this device in `dir`.
pub fn set_local_dir(dir: PathBuf) {
    if let Ok(mut kept) = LOCAL_DIR.write() {
        *kept = Some(dir);
    }
}

/// How far a curve is let stray from the lines it is drawn as, in ems, and the most lines one curve becomes.
const TOLERANCE: f32 = 0.0025;
const MOST_PIECES: u32 = 16;
/// Where the baseline is from the top of a character's square, in ems: a Chinese character's, and the board's own
/// English letters' (assets/glyphs/handwritten.json).
const BASELINE: f32 = 0.86;
const LATIN_BASELINE: f32 = 0.887;
/// The board's English capitals are this tall, in ems; a Latin font's are made as tall.
const LATIN_CAPITALS: f32 = 0.63;

/// The contours of one glyph, in font units, y up, each closed.
#[derive(Default)]
struct Contours {
    rings: Vec<Vec<Pt>>,
    tolerance: f32,
}

impl Contours {
    fn pieces(&self, bend: f32) -> u32 {
        // A curve n lines long strays by about its bend / n² from them.
        ((bend / self.tolerance).sqrt().ceil() as u32).clamp(1, MOST_PIECES)
    }

    fn last(&self) -> Pt {
        self.rings.last().and_then(|r| r.last()).copied().unwrap_or([0.0, 0.0])
    }

    fn close_ring(&mut self) {
        if let Some(ring) = self.rings.last_mut() {
            if let (Some(&first), Some(&last)) = (ring.first(), ring.last()) {
                if first != last {
                    ring.push(first);
                }
            }
        }
    }
}

#[cfg(feature = "hands")]
impl ttf_parser::OutlineBuilder for Contours {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close_ring();
        self.rings.push(vec![[x, y]]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if let Some(ring) = self.rings.last_mut() {
            ring.push([x, y]);
        }
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = self.last();
        // Its second derivative is constant: twice (p0 - 2 p1 + p2); a chord of 1/n strays by a quarter of it / n².
        let bend = (p0[0] - 2.0 * x1 + x).hypot(p0[1] - 2.0 * y1 + y) / 4.0;
        let n = self.pieces(bend);
        let Some(ring) = self.rings.last_mut() else { return };
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            ring.push([u * u * p0[0] + 2.0 * u * t * x1 + t * t * x, u * u * p0[1] + 2.0 * u * t * y1 + t * t * y]);
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = self.last();
        // Its second derivative is at most six times the larger of its two second differences; a chord of 1/n strays
        // by an eighth of that / n².
        let d1 = (p0[0] - 2.0 * x1 + x2).hypot(p0[1] - 2.0 * y1 + y2);
        let d2 = (x1 - 2.0 * x2 + x).hypot(y1 - 2.0 * y2 + y);
        let n = self.pieces(d1.max(d2) * 6.0 / 8.0);
        let Some(ring) = self.rings.last_mut() else { return };
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            ring.push([a * p0[0] + b * x1 + c * x2 + d * x, a * p0[1] + b * y1 + c * y2 + d * y]);
        }
    }

    fn close(&mut self) {
        self.close_ring();
    }
}

/// The rings as one polygon: each closed, and each after the first joined from the first's first point and back
/// the same way, so every ring keeps its direction and the joins enclose nothing.
pub(crate) fn joined(rings: &[Vec<Pt>]) -> Vec<Pt> {
    let mut rings = rings.iter().filter(|r| r.len() >= 3);
    let Some(first) = rings.next() else { return vec![] };
    let anchor = first[0];
    let mut out = first.clone();
    if out.last() != Some(&anchor) {
        out.push(anchor);
    }
    for ring in rings {
        out.extend_from_slice(ring);
        if ring.last() != ring.first() {
            out.push(ring[0]);
        }
        out.push(anchor);
    }
    out
}

/// The polygon moved into a character's square, the same shape: only when it reaches past it (a stroke that runs
/// out of its box in the font), made smaller about its middle until it fits, and moved in.
pub(crate) fn fit(mut points: Vec<Pt>, width: f32) -> Vec<Pt> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &points {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    if points.is_empty() || (x0 >= 0.0 && y0 >= 0.0 && x1 <= width && y1 <= 1.0) {
        return points;
    }
    let k = (width / (x1 - x0).max(f32::EPSILON)).min(1.0 / (y1 - y0).max(f32::EPSILON)).min(1.0);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (w, h) = ((x1 - x0) * k, (y1 - y0) * k);
    // Where its middle can be with all of it inside.
    let mx = cx.clamp(w / 2.0, (width - w / 2.0).max(w / 2.0));
    let my = cy.clamp(h / 2.0, (1.0 - h / 2.0).max(h / 2.0));
    for p in &mut points {
        *p = [mx + (p[0] - cx) * k, my + (p[1] - cy) * k];
    }
    points
}

/// A font, read: kept for the rest of the run once it is, so a character is looked up in it with no lock taken and
/// no file read.
pub struct Font {
    #[cfg(feature = "hands")]
    face: ttf_parser::Face<'static>,
}

impl Font {
    /// The font's character as one polygon in ems (y down, its square 0..1), or `None` where it has none.
    /// A Chinese character sits on [`BASELINE`] in a square one wide. A Latin letter takes `latin`'s advance, the
    /// board's own letter's (so lines are as long as they were laid out), at the board's height for capitals.
    #[cfg(feature = "hands")]
    pub(crate) fn outline(&self, ch: char, latin: Option<f32>) -> Option<Vec<Pt>> {
        let id = self.face.glyph_index(ch)?;
        let em = f32::from(self.face.units_per_em().max(1));
        let mut contours = Contours { rings: vec![], tolerance: TOLERANCE * em };
        self.face.outline_glyph(id, &mut contours)?;
        contours.close_ring();
        let polygon = joined(&contours.rings);
        if polygon.len() < 3 {
            return None;
        }
        let Some(advance) = latin else {
            return Some(fit(polygon.into_iter().map(|[x, y]| [x / em, BASELINE - y / em]).collect(), 1.0));
        };
        let capitals = self.face.capital_height().filter(|h| *h > 0).map_or(0.7 * em, f32::from);
        let own = f32::from(self.face.glyph_hor_advance(id).unwrap_or(0));
        let mut k = LATIN_CAPITALS / capitals;
        // Wider than the board's letter: as much smaller as it takes to fit its room.
        if own * k > advance && own > 0.0 {
            k = advance / own;
        }
        let dx = (advance - own * k) / 2.0;
        Some(fit(polygon.into_iter().map(|[x, y]| [dx + x * k, LATIN_BASELINE - y * k]).collect(), advance))
    }

    #[cfg(not(feature = "hands"))]
    pub(crate) fn outline(&self, _: char, _: Option<f32>) -> Option<Vec<Pt>> {
        None
    }
}

/// The font, read the first time it is wanted and then kept, one of each at most however many ask at once; `None`
/// where it is not on this device or is not the file it should be. A built-in font is read where it lies. A local one
/// is read only from the app's own folder, only at its known length, and only kept once its digest is the known one
/// and it reads as a font: otherwise nothing of it is kept, and it is tried again when next asked (after it is
/// brought in). Called as the hand is chosen, and for a Chinese character no hand has (a built-in font, no lock, each
/// character once: the glyphs keep it), never as a board is drawn.
#[cfg(feature = "hands")]
pub fn font(face: Face) -> Option<&'static Font> {
    use std::sync::OnceLock;
    static BUILT_IN: [OnceLock<Option<&'static Font>>; Face::ALL.len()] = [const { OnceLock::new() }; Face::ALL.len()];
    let slot = face as usize;
    if face.local().is_none() {
        return *BUILT_IN[slot].get_or_init(|| {
            let bytes: &'static [u8] = match face {
                Face::ZhiMang => include_bytes!("../../../assets/fonts/hands/zhimangxing.ttf"),
                Face::Yozai => include_bytes!("../../../assets/fonts/hands/yozai.ttf"),
                Face::WenKai => include_bytes!("../../../assets/fonts/hands/lxgw-wenkai.ttf"),
                Face::MarkerGothic => include_bytes!("../../../assets/fonts/hands/lxgw-marker-gothic.ttf"),
                Face::Kalam => include_bytes!("../../../assets/fonts/hands/kalam.ttf"),
                Face::PatrickHand => include_bytes!("../../../assets/fonts/hands/patrick-hand.ttf"),
                _ => return None,
            };
            match ttf_parser::Face::parse(bytes, 0) {
                Ok(face) => Some(&*Box::leak(Box::new(Font { face }))),
                Err(e) => {
                    eprintln!("the {} font is damaged, so it is not used: {e}", face.slug());
                    None
                }
            }
        });
    }
    // Held while it is read, so two asking at once read it once.
    let mut kept = LOCAL[slot].lock().ok()?;
    if let Slot::Read(font) = *kept {
        return Some(font);
    }
    let local = face.local()?;
    let file = face.local_file()?;
    // Not brought in yet: nothing to say.
    let stamp = Stamp::of(&file)?;
    // Turned away, and the same copy still: not read again.
    if matches!(*kept, Slot::Refused(was) if was == stamp) {
        return None;
    }
    match read_known(&file, local.size).and_then(|bytes| {
        anyhow::ensure!(sha256(&bytes).eq_ignore_ascii_case(local.sha256), "it is not the file it was brought in from");
        anyhow::ensure!(ttf_parser::Face::parse(&bytes, 0).is_ok(), "it does not read as a font");
        Ok(bytes)
    }) {
        Ok(bytes) => {
            // Checked: now, and only now, kept for the run.
            let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            let font: &'static Font = Box::leak(Box::new(Font { face: ttf_parser::Face::parse(bytes, 0).ok()? }));
            *kept = Slot::Read(font);
            Some(font)
        }
        Err(e) => {
            eprintln!("the {} font on this device is not used: {e:#}", face.slug());
            *kept = Slot::Refused(stamp);
            None
        }
    }
}

#[cfg(not(feature = "hands"))]
pub fn font(_: Face) -> Option<&'static Font> {
    None
}

/// A file read only if it is a plain file (not a link) of exactly `size` bytes, and never more than that read.
#[cfg(feature = "hands")]
fn read_known(path: &std::path::Path, size: u64) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    let meta = std::fs::symlink_metadata(path)?;
    anyhow::ensure!(meta.is_file(), "it is not a plain file");
    anyhow::ensure!(meta.len() == size, "it is {} bytes, not {size}", meta.len());
    let mut bytes = Vec::with_capacity(size as usize);
    std::fs::File::open(path)?.take(size + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 == size, "it changed as it was read");
    Ok(bytes)
}

#[cfg(feature = "hands")]
fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// Why a file was not brought in as one of the local fonts.
#[derive(Debug, PartialEq, Eq)]
pub enum NotBroughtIn {
    /// It is not one of the five files known ([`Face::local`]): nothing of it was kept.
    Unknown,
    /// It could not be read, or kept in the app's folder.
    Failed(String),
}

/// Bring a file chosen on this device in as the local font it is, if it is one: its length looked at before anything
/// is read, then read only that far and known by its digest, and copied whole into the app's own folder (written
/// beside and then moved in place, so a half-written one is never there). Nothing of it is kept in memory; the font
/// is read from the copy when it is chosen. Doing it again with the same file only writes the same copy again.
#[cfg(feature = "hands")]
pub fn bring_in(from: &std::path::Path) -> Result<Face, NotBroughtIn> {
    let failed = |e: &dyn std::fmt::Display| NotBroughtIn::Failed(e.to_string());
    let len = std::fs::metadata(from).map_err(|e| failed(&e))?.len();
    let Some(size) = Face::ALL.into_iter().filter_map(|f| f.local()).map(|l| l.size).find(|s| *s == len) else {
        return Err(NotBroughtIn::Unknown);
    };
    let bytes = {
        use std::io::Read;
        let mut bytes = Vec::with_capacity(size as usize);
        std::fs::File::open(from).and_then(|f| f.take(size + 1).read_to_end(&mut bytes)).map_err(|e| failed(&e))?;
        bytes
    };
    let face = Face::local_of(bytes.len() as u64, &sha256(&bytes)).ok_or(NotBroughtIn::Unknown)?;
    let file = face.local_file().ok_or_else(|| failed(&"there is no folder for fonts"))?;
    let part = file.with_extension("ttf.part");
    let write = || -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&part, &bytes)?;
        std::fs::rename(&part, &file)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        failed(&e)
    })?;
    // A copy turned away before is replaced: the new one is read when it is chosen.
    if let Ok(mut kept) = LOCAL[face as usize].lock() {
        if matches!(*kept, Slot::Refused(_)) {
            *kept = Slot::Unread;
        }
    }
    Ok(face)
}

#[cfg(not(feature = "hands"))]
pub fn bring_in(_: &std::path::Path) -> Result<Face, NotBroughtIn> {
    Err(NotBroughtIn::Failed("this build has no fonts".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The area a polygon encloses, signed, by the shoelace formula: what the nonzero rule fills, for one that does
    /// not cross itself.
    fn area(p: &[Pt]) -> f32 {
        p.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f32>() / 2.0
    }

    fn square(x: f32, y: f32, s: f32, clockwise: bool) -> Vec<Pt> {
        let mut ring = vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]];
        if !clockwise {
            ring.reverse();
        }
        ring
    }

    /// 口: an outer ring and a counter the other way round, joined into one polygon that encloses the ring between
    /// them and leaves the counter open, the join adding nothing and the two rings' points all there, in order.
    #[test]
    fn rings_join_into_one_polygon_with_its_counters_open() {
        let (outer, inner) = (square(0.0, 0.0, 10.0, true), square(3.0, 3.0, 4.0, false));
        let one = joined(&[outer.clone(), inner.clone()]);
        assert_eq!(one.first(), one.last(), "closed where it starts");
        assert_eq!(one[..5], [outer.as_slice(), &outer[..1]].concat()[..], "the first ring, closed");
        assert_eq!(one[5..10], [inner.as_slice(), &inner[..1]].concat()[..], "then the counter, closed, in its own direction");
        assert!((area(&one) - (100.0 - 16.0)).abs() < 1e-3, "the counter stays open: {}", area(&one));
        // 回: a third ring inside the counter, the outer's way round, is filled again.
        let three = joined(&[outer, inner, square(4.0, 4.0, 2.0, true)]);
        assert!((area(&three) - (100.0 - 16.0 + 4.0)).abs() < 1e-3);
        // A ring of fewer than three points is no ring.
        assert_eq!(joined(&[vec![[0.0, 0.0], [1.0, 1.0]]]), Vec::<Pt>::new());
    }

    /// A character inside its square is left as it is; one that reaches out of it is made smaller about its
    /// middle, the same shape, until it fits, and moved in.
    #[test]
    fn a_character_that_leaves_its_square_is_drawn_in_the_same_shape() {
        let inside = vec![[0.1, 0.1], [0.9, 0.1], [0.9, 0.9]];
        assert_eq!(fit(inside.clone(), 1.0), inside);
        let tall = fit(vec![[0.2, -0.1], [0.6, -0.1], [0.6, 1.3], [0.2, 1.3]], 1.0);
        let (x0, x1) = (tall.iter().map(|p| p[0]).fold(f32::MAX, f32::min), tall.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
        let (y0, y1) = (tall.iter().map(|p| p[1]).fold(f32::MAX, f32::min), tall.iter().map(|p| p[1]).fold(f32::MIN, f32::max));
        assert!(x0 >= 0.0 && y0 >= -1e-6 && x1 <= 1.0 && y1 <= 1.0 + 1e-6);
        assert!(((x1 - x0) / (y1 - y0) - 0.4 / 1.4).abs() < 1e-4, "as wide for its height as it was");
    }

    #[test]
    fn a_curve_becomes_lines_close_to_it_and_never_more_than_sixteen() {
        let mut c = Contours { rings: vec![vec![[0.0, 0.0]]], tolerance: TOLERANCE * 1000.0 };
        #[cfg(feature = "hands")]
        {
            use ttf_parser::OutlineBuilder;
            let pieces = |c: &Contours| c.rings[0].len() - 1;
            c.quad_to(500.0, 1000.0, 1000.0, 0.0);
            assert!((2..=16).contains(&pieces(&c)), "{}", pieces(&c));
            // Every point on the curve.
            let n = pieces(&c) as f32;
            for (i, p) in c.rings[0].iter().enumerate() {
                let t = i as f32 / n;
                assert!((p[1] - 2.0 * (1.0 - t) * t * 1000.0).abs() < 1e-2);
            }
            c.rings = vec![vec![[0.0, 0.0]]];
            c.quad_to(0.5, 0.0, 1.0, 0.0);
            assert_eq!(pieces(&c), 1, "a straight one stays one line");
            c.rings = vec![vec![[0.0, 0.0]]];
            c.curve_to(0.0, 1e6, 1e6, 1e6, 1e6, 0.0);
            assert_eq!(pieces(&c), 16);
        }
        c.rings = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]];
        c.close_ring();
        assert_eq!(c.rings[0].last(), Some(&[0.0, 0.0]), "a ring is closed");
    }

    #[test]
    fn a_face_is_saved_by_its_slug_and_the_local_ones_by_their_file() {
        for face in Face::ALL {
            assert_eq!(Face::from_slug(face.slug()), Some(face));
        }
        assert_eq!(Face::from_slug("standard"), None);
        for (i, face) in Face::ALL.into_iter().enumerate() {
            assert_eq!(face as usize, i, "each font has its own slot");
        }
        assert_eq!(Face::chinese().count(), 9);
        let locals: Vec<Face> = Face::ALL.into_iter().filter(|f| f.local().is_some()).collect();
        assert_eq!(locals.len(), 5);
        for face in &locals {
            let l = face.local().unwrap();
            assert_eq!(l.sha256.len(), 64);
            assert_eq!(Face::local_of(l.size, &l.sha256.to_uppercase()), Some(*face));
            assert_eq!(Face::local_of(l.size + 1, l.sha256), None, "the length must match too");
        }
        assert_eq!(Face::local_of(4_063_532, "644e0cae9b40f0b10ab729a01bd32032e3973bac22be3dccae01bf6ae7fde969"), None, "a built-in font is not brought in");
    }

    /// The fonts the program carries are whole: each has the characters it is chosen for, as one polygon in its
    /// square, its counters open (口 encloses less than its outline's square), and 志莽行书 a running hand's 会议.
    #[cfg(feature = "hands")]
    #[test]
    fn the_built_in_fonts_draw_what_they_are_for() {
        for face in Face::ALL.into_iter().filter(|f| f.local().is_none()) {
            let font = font(face).unwrap_or_else(|| panic!("{} reads", face.slug()));
            let sample: &[char] = if face.latin() { &['A', 'g', 'x', '0'] } else { &['会', '议', '口', '回', '中'] };
            for &ch in sample {
                let p = font.outline(ch, face.latin().then_some(0.6)).unwrap_or_else(|| panic!("{} has {ch}", face.slug()));
                let width = if face.latin() { 0.6 } else { 1.0 };
                assert!(p.iter().all(|q| (-1e-4..=width + 1e-4).contains(&q[0]) && (-1e-4..=1.0001).contains(&q[1])), "{} {ch} in its square", face.slug());
                assert_eq!(p.first(), p.last());
            }
            if !face.latin() {
                let kou = font.outline('口', None).unwrap();
                let (x0, x1) = (kou.iter().map(|p| p[0]).fold(f32::MAX, f32::min), kou.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
                let (y0, y1) = (kou.iter().map(|p| p[1]).fold(f32::MAX, f32::min), kou.iter().map(|p| p[1]).fold(f32::MIN, f32::max));
                assert!(area(&kou).abs() < 0.7 * (x1 - x0) * (y1 - y0), "{}'s 口 is open inside", face.slug());
            }
        }
        assert!(font(Face::Kalam).unwrap().outline('会', None).is_none(), "an English font has no Chinese");
    }

    /// Only one of the five known files is brought in, judged by its length before anything is read and then by its
    /// digest; a file of the right length that is not it is turned away and leaves nothing in the folder. A copy in
    /// the folder that is not the file (changed since, or put there) is never used, however often it is asked for.
    #[cfg(feature = "hands")]
    #[test]
    fn only_a_known_file_is_brought_in_or_read() {
        let dir = std::env::temp_dir().join(format!("alcyo-hands-{}", std::process::id()));
        let fonts = dir.join("fonts");
        std::fs::create_dir_all(&dir).unwrap();
        set_local_dir(fonts.clone());
        let small = dir.join("small.ttf");
        std::fs::write(&small, b"not a font").unwrap();
        assert_eq!(bring_in(&small), Err(NotBroughtIn::Unknown));
        let size = Face::LiGuofu.local().unwrap().size;
        let lookalike = dir.join("lookalike.ttf");
        std::fs::write(&lookalike, vec![0u8; size as usize]).unwrap();
        assert_eq!(bring_in(&lookalike), Err(NotBroughtIn::Unknown), "the right length is not enough");
        assert!(!fonts.exists() || std::fs::read_dir(&fonts).unwrap().next().is_none(), "nothing kept");
        assert!(matches!(bring_in(&dir.join("missing.ttf")), Err(NotBroughtIn::Failed(_))));
        // Put in the folder by hand: as long as the font, and not it.
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::rename(&lookalike, Face::LiGuofu.local_file().unwrap()).unwrap();
        assert_eq!(Face::LiGuofu.here(), Here::Yes, "looked at, before it is read, it seems to be there");
        for _ in 0..3 {
            assert!(font(Face::LiGuofu).is_none(), "but it is never read as the font");
        }
        assert_eq!(Face::LiGuofu.here(), Here::Damaged, "and once turned away, says so, so it can be brought in again");
        assert!(!Face::LiGuofu.available());
        assert_eq!(Face::Qingye.here(), Here::NotBroughtIn);
        assert!(font(Face::Qingye).is_none(), "one not brought in");
        // Cut short: damaged without being read.
        std::fs::write(Face::Qingye.local_file().unwrap(), b"short").unwrap();
        assert_eq!(Face::Qingye.here(), Here::Damaged);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
