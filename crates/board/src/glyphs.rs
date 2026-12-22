//! Character -> strokes, using the data files the current app ships.
//! Points are in font units: size = 1, (0.5, 0.5) is the middle of the character.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::hands::{Face, Font};

pub type Pt = [f32; 2];
pub type Stroke = Vec<Pt>;

#[derive(Clone, Debug, Deserialize)]
pub struct Glyph {
    pub strokes: Vec<Stroke>,
    pub advance: f32,
    /// English strokes keep full weight; Chinese and Japanese are thinner by default.
    #[serde(default)]
    pub latin: bool,
    /// A font's character (crate::hands): `strokes` is one closed outline to fill as it is, not lines for a pen.
    #[serde(default)]
    pub filled: bool,
}

/// Chinese punctuation has no stroke data, so a few hand-picked strokes stand in, as in glyphs.ts.
const PUNCT: &[(char, &[&[Pt]], f32)] = &[
    ('·', &[&[[0.24, 0.47], [0.26, 0.5]]], 0.5),
    ('–', &[&[[0.08, 0.55], [0.65, 0.54]]], 0.75),
    ('，', &[&[[0.22, 0.78], [0.26, 0.84], [0.2, 0.95]]], 0.5),
    ('。', &[&[[0.22, 0.76], [0.3, 0.74], [0.34, 0.82], [0.27, 0.88], [0.2, 0.83], [0.22, 0.76]]], 0.5),
    ('、', &[&[[0.18, 0.74], [0.3, 0.86]]], 0.5),
    ('：', &[&[[0.25, 0.38], [0.26, 0.42]], &[[0.25, 0.74], [0.26, 0.78]]], 0.5),
    ('；', &[&[[0.25, 0.38], [0.26, 0.42]], &[[0.27, 0.74], [0.22, 0.92]]], 0.5),
    ('？', &[&[[0.28, 0.3], [0.4, 0.18], [0.58, 0.2], [0.62, 0.34], [0.45, 0.5], [0.44, 0.64]], &[[0.44, 0.8], [0.45, 0.84]]], 0.8),
    ('！', &[&[[0.4, 0.18], [0.38, 0.64]], &[[0.38, 0.8], [0.39, 0.84]]], 0.6),
    ('（', &[&[[0.5, 0.1], [0.32, 0.4], [0.32, 0.7], [0.5, 0.98]]], 0.6),
    ('）', &[&[[0.2, 0.1], [0.38, 0.4], [0.38, 0.7], [0.2, 0.98]]], 0.6),
    ('「', &[&[[0.5, 0.12], [0.3, 0.12], [0.3, 0.6]]], 0.6),
    ('」', &[&[[0.3, 0.5], [0.3, 0.95], [0.1, 0.95]]], 0.6),
    ('—', &[&[[0.05, 0.55], [0.95, 0.53]]], 1.0),
    ('→', &[&[[0.05, 0.55], [0.9, 0.55]], &[[0.68, 0.4], [0.92, 0.55], [0.68, 0.7]]], 1.0),
    ('−', &[&[[0.15, 0.55], [0.75, 0.55]]], 0.9),
    ('×', &[&[[0.2, 0.35], [0.65, 0.78]], &[[0.65, 0.35], [0.2, 0.78]]], 0.85),
    ('★', &[&[[0.5, 0.1], [0.62, 0.42], [0.95, 0.42], [0.68, 0.62], [0.78, 0.95], [0.5, 0.74], [0.22, 0.95], [0.32, 0.62], [0.05, 0.42], [0.38, 0.42], [0.5, 0.1]]], 1.0),
    ('↳', &[&[[0.2, 0.2], [0.2, 0.7], [0.8, 0.7]], &[[0.62, 0.55], [0.82, 0.7], [0.62, 0.85]]], 0.9),
];

/// The stroke data for Chinese and Japanese characters.
#[derive(Clone)]
pub enum HanziSource {
    /// One file holding them all, as an install ships them.
    Pack(PathBuf),
    /// One JSON file per character, as `alcyo-tools fetch glyphs` generates them in a checkout.
    Directory(PathBuf),
    /// A pack already in memory, as a web page carries a few characters of one.
    PackBytes(&'static [u8]),
    /// The source inside, written as chosen in Settings.
    Chosen(Box<HanziSource>, Writing),
}

/// The hand Chinese is written in, as chosen in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hand {
    /// The standard strokes.
    #[default]
    Standard,
    /// Shouji's (手记) strokes, where it has the character.
    Shouji,
    /// A font's characters, filled (crate::hands). Only a character it lacks is written otherwise: in Shouji's
    /// strokes, and where Shouji has none either, the standard ones. A font not on this device writes as the default
    /// one, 志莽行书.
    Font(Face),
}

/// How the board is written, as chosen in Settings. It travels with the strokes' source, so whatever draws a
/// board from the app's source (exports, sharing, the meetings' pictures) writes it the same way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Writing {
    /// The hand Chinese is written in.
    pub chinese: Hand,
    /// A font English and other Latin letters are written in, where it has the letter; `None`, the board's own.
    pub latin: Option<Face>,
    /// White paper and black ink: what the board writes by itself is all in black, its highlights become lines
    /// under the words, and the paper of exports is white. What a hand drew keeps its colours.
    pub mono: bool,
}

impl HanziSource {
    /// This source, written as `writing` says.
    pub fn with_writing(self, writing: Writing) -> Self {
        let mut base = self;
        while let Self::Chosen(inner, _) = base {
            base = *inner;
        }
        if writing == Writing::default() { base } else { Self::Chosen(Box::new(base), writing) }
    }

    pub fn writing(&self) -> Writing {
        match self {
            Self::Chosen(_, writing) => *writing,
            _ => Writing::default(),
        }
    }

    /// The source the standard strokes come from, however the board is written.
    pub fn base(&self) -> &Self {
        match self {
            Self::Chosen(inner, _) => inner.base(),
            other => other,
        }
    }
}

/// Shouji (手记): Chinese handwriting traced from LXGW's Yozai by scripts/shouji-strokes.py, its license in
/// assets/licenses/handwritten-shouji-OFL.txt. Built into the program with the `shouji` feature, and read
/// where it lies, the first time it is wanted: nothing is copied, and choosing the standard strokes never
/// touches it.
#[cfg(feature = "shouji")]
fn shouji() -> Option<&'static Pack> {
    use std::sync::OnceLock;
    static PACK: OnceLock<Option<Pack>> = OnceLock::new();
    PACK.get_or_init(|| match Pack::parse_static(include_bytes!("../../../assets/glyphs/shouji.pack")) {
        Ok(pack) => Some(pack),
        Err(e) => {
            eprintln!("the Shouji strokes are damaged, so the standard ones are used: {e:#}");
            None
        }
    })
    .as_ref()
}

#[cfg(not(feature = "shouji"))]
fn shouji() -> Option<&'static Pack> {
    None
}

enum Hanzi {
    Pack(Pack),
    Directory(PathBuf),
}

pub struct Glyphs {
    latin: HashMap<char, Arc<Glyph>>,
    cursive: HashMap<char, Arc<Glyph>>,
    punct: HashMap<char, Arc<Glyph>>,
    kana: HashMap<char, Arc<Glyph>>,
    source: Hanzi,
    /// How the board is written, as asked.
    writing: Writing,
    /// Shouji's strokes, written in place of the standard ones where it has the character.
    shouji: Option<&'static Pack>,
    /// The font Chinese is written in, as it is on this device: the one chosen, or the default where that one is
    /// not here. Read when chosen: a character is then looked up in it with no lock and no file. Kana and Hangul
    /// are written in it too, where it has them.
    face: Option<(Face, &'static Font)>,
    /// The font Latin letters are written in, when one is chosen and here.
    latin_face: Option<(Face, &'static Font)>,
    hanzi: HashMap<char, Option<Arc<Glyph>>>,
    /// Latin letters in `latin_face`, looked up so far (`None` where it has no such letter).
    lettered: HashMap<char, Option<Arc<Glyph>>>,
    messy: f32,
}

impl Glyphs {
    /// Latin and kana data are built in; only the much larger Chinese data comes from `source`.
    pub fn load(source: HanziSource) -> Result<Self> {
        let table: HashMap<String, Glyph> = serde_json::from_str(include_str!("../../../assets/glyphs/handwritten.json"))?;
        let latin = table
            .into_iter()
            .filter_map(|(k, g)| Some((k.chars().next()?, Arc::new(Glyph { latin: true, ..g }))))
            .collect();
        let table: HashMap<String, Glyph> = serde_json::from_str(include_str!("../../../assets/glyphs/cursive.json"))?;
        let cursive = table
            .into_iter()
            .filter_map(|(k, g)| Some((k.chars().next()?, Arc::new(Glyph { latin: true, ..g }))))
            .collect();
        let table: HashMap<String, Glyph> = serde_json::from_str(include_str!("../../../assets/glyphs/kana.json"))?;
        let kana = table.into_iter().filter_map(|(k, g)| Some((k.chars().next()?, Arc::new(g)))).collect();
        let punct = PUNCT
            .iter()
            .map(|(c, strokes, advance)| (*c, Arc::new(Glyph { strokes: strokes.iter().map(|s| s.to_vec()).collect(), advance: *advance, latin: false, filled: false })))
            .collect();
        let writing = source.writing();
        let source = match source.with_writing(Writing::default()) {
            HanziSource::Pack(path) => Hanzi::Pack(Pack::read(&path)?),
            HanziSource::Directory(path) => Hanzi::Directory(path),
            HanziSource::PackBytes(bytes) => Hanzi::Pack(Pack::parse_static(bytes).context("the glyph pack is damaged")?),
            HanziSource::Chosen(..) => unreachable!("taken off above"),
        };
        let mut glyphs = Self { latin, cursive, punct, kana, source, writing: Writing::default(), shouji: None, face: None, latin_face: None, hanzi: HashMap::new(), lettered: HashMap::new(), messy: 0.0 };
        glyphs.set_writing(writing);
        Ok(glyphs)
    }

    /// Write the board as `writing` says from now on. With Shouji, Chinese characters are in its hand where it
    /// has them; in a font, in the font's; Latin letters in a font where one is chosen; every other character, and
    /// the messiness, stay as they are. Without the built-in strokes or fonts the standard strokes are used.
    /// A font is read only when it is chosen, and only once.
    pub fn set_writing(&mut self, writing: Writing) {
        // Shouji's strokes, for its own hand and for what a font lacks: built in, read where they lie.
        let shouji = writing.chinese != Hand::Standard;
        let had = self.writing.chinese != Hand::Standard;
        if shouji != had || (shouji && self.shouji.is_none()) {
            self.use_shouji(if shouji { self::shouji() } else { None });
        }
        let face = match writing.chinese {
            Hand::Font(face) => [face, Face::ZhiMang].into_iter().filter(|f| !f.latin()).find_map(|f| Some((f, crate::hands::font(f)?))),
            _ => None,
        };
        if face.map(|f| f.0) != self.face.map(|f| f.0) {
            self.face = face;
            self.hanzi.clear();
        }
        let latin_face = writing.latin.filter(|f| f.latin()).and_then(|f| Some((f, crate::hands::font(f)?)));
        if latin_face.map(|f| f.0) != self.latin_face.map(|f| f.0) {
            self.latin_face = latin_face;
            self.lettered.clear();
        }
        self.writing = writing;
    }

    /// The font Chinese is being written in, if any: the one chosen, or the default where that one is not here.
    pub fn face(&self) -> Option<Face> {
        self.face.map(|f| f.0)
    }

    /// The font Latin letters are being written in, if any.
    pub fn latin_face(&self) -> Option<Face> {
        self.latin_face.map(|f| f.0)
    }

    /// How the board is written, as asked.
    pub fn writing(&self) -> Writing {
        self.writing
    }

    /// Whether Shouji's strokes are at hand: for its own hand, or for a character a font lacks.
    pub fn shouji(&self) -> bool {
        self.shouji.is_some()
    }

    /// White paper and black ink.
    pub fn mono(&self) -> bool {
        self.writing.mono
    }

    /// The paper a board is drawn on away from the screen: white for white paper and black ink.
    pub fn paper(&self) -> u32 {
        if self.writing.mono { 0xff_ff_ff } else { crate::compose::PAPER }
    }

    fn use_shouji(&mut self, pack: Option<&'static Pack>) {
        if pack.map(std::ptr::from_ref) != self.shouji.map(std::ptr::from_ref) {
            // The characters looked up so far are in the other hand.
            self.hanzi.clear();
        }
        self.shouji = pack;
    }

    /// An Alcyo checkout with `assets/hanzi` generated.
    pub fn from_checkout(root: &Path) -> Result<Self> {
        Self::load(HanziSource::Directory(root.join("assets/hanzi")))
    }

    /// How messy the hand writing with these is, from 0 (neat, the default) to 1.
    pub fn messy(&self) -> f32 {
        self.messy
    }

    pub fn set_messy(&mut self, messy: f32) {
        self.messy = messy.clamp(0.0, 1.0);
    }

    /// A small English letter joined up, as a messy hand writes it (Hershey script).
    pub fn cursive(&self, ch: char) -> Option<Arc<Glyph>> {
        self.cursive.get(&ch).cloned()
    }

    /// Characters without data return `None`; the caller leaves a blank advance.
    /// A Chinese character's strokes, as a test gives them: CI does not fetch the stroke data.
    #[cfg(test)]
    pub(crate) fn add_hanzi(&mut self, ch: char, strokes: Vec<Stroke>) {
        self.hanzi.insert(ch, Some(Arc::new(Glyph { strokes, advance: 1.0, latin: false, filled: false })));
    }

    /// A character as a font's outline, as a test gives it: the fonts are built in only with the `hands` feature.
    #[cfg(test)]
    pub(crate) fn add_filled(&mut self, ch: char, outline: Stroke) {
        self.hanzi.insert(ch, Some(Arc::new(Glyph { strokes: vec![outline], advance: 1.0, latin: false, filled: true })));
    }

    pub fn get(&mut self, ch: char) -> Option<Arc<Glyph>> {
        if let Some(g) = self.punct.get(&ch) {
            return Some(g.clone());
        }
        // Kana in the font where it has them, as Chinese is; else in their own strokes, whatever the hand.
        let kana = self.kana.get(&ch).cloned();
        if kana.is_some() && self.face.is_none() {
            return kana;
        }
        // Full-width letters and digits reuse the English strokes.
        let plain = match ch {
            '！'..='～' => char::from_u32(ch as u32 - 0xfee0).unwrap_or(ch),
            _ => ch,
        };
        if let Some(g) = self.latin.get(&plain).cloned() {
            return Some(self.lettered(plain, &g).unwrap_or(g));
        }
        if let Some(g) = self.hanzi.get(&ch) {
            return g.clone();
        }
        // In the font where it has the character; only one it lacks in Shouji's strokes, or the standard ones (kana in
        // their own); and one none of them has in a font built in, rather than left out.
        let filled = self.face.filter(|_| kana.is_some() || is_han(ch) || is_hangul(ch)).and_then(|(_, font)| font.outline(ch, None)).map(whole);
        let g = filled
            .or(kana)
            .or_else(|| {
                let medians = self.shouji.and_then(|pack| pack.get(ch)).or_else(|| match &self.source {
                    Hanzi::Pack(pack) => pack.get(ch),
                    Hanzi::Directory(dir) => read_medians(dir, ch),
                });
                medians.map(|strokes| Arc::new(glyph_from(strokes)))
            })
            .or_else(|| spare(ch));
        self.hanzi.insert(ch, g.clone());
        g
    }

    /// A Latin letter in the chosen font, as wide as the board's own `g` so lines keep the length they were laid
    /// out at; `None` with no such font, or where it has no such letter.
    fn lettered(&mut self, ch: char, g: &Glyph) -> Option<Arc<Glyph>> {
        let (_, font) = self.latin_face?;
        self.lettered
            .entry(ch)
            .or_insert_with(|| font.outline(ch, Some(g.advance)).map(|outline| Arc::new(Glyph { strokes: vec![outline], advance: g.advance, latin: true, filled: true })))
            .clone()
    }
}

/// A Chinese character, of those a Chinese font is used for: the unified ideographs and their extensions, the
/// compatibility ones, and all of the two planes given to ideographs (extensions H and J and later ones among them).
fn is_han(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFD)
}

/// Korean: the syllables, and the letters they are made of.
fn is_hangul(ch: char) -> bool {
    matches!(ch as u32, 0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7A3)
}

/// A font's character as a glyph: one filled outline, a square wide.
fn whole(outline: Vec<Pt>) -> Arc<Glyph> {
    Arc::new(Glyph { strokes: vec![outline], advance: 1.0, latin: false, filled: true })
}

/// A Chinese character that neither the chosen font nor any strokes have, in whatever hand: whole, in LXGW WenKai,
/// else Yozai, which between them have every character the fonts built in have (𠮷 is in WenKai, 𠅘 only in Yozai).
/// It was left out of the line, a gap where it should be. Korean, which has no strokes, likewise: WenKai has all of
/// it. Each is read once, the first time it is wanted; nothing without the fonts built in.
fn spare(ch: char) -> Option<Arc<Glyph>> {
    if !is_han(ch) && !is_hangul(ch) {
        return None;
    }
    [Face::WenKai, Face::Yozai].into_iter().find_map(|face| crate::hands::font(face)?.outline(ch, None)).map(whole)
}

/// Medians from hanzi-writer: a 1024 square with y up and the baseline at 900.
fn glyph_from(medians: Vec<Vec<[f32; 2]>>) -> Glyph {
    let strokes = medians
        .into_iter()
        .map(|s| s.into_iter().map(|p| [p[0] / 1024.0, (900.0 - p[1]) / 1024.0]).collect())
        .collect();
    Glyph { strokes, advance: 1.0, latin: false, filled: false }
}

fn read_medians(dir: &Path, ch: char) -> Option<Vec<Vec<[f32; 2]>>> {
    serde_json::from_slice(&std::fs::read(dir.join(format!("{ch}.json"))).ok()?).ok()
}

const PACK_MAGIC: &[u8; 8] = b"BCGLYPH1";

/// Every character in one file: a sorted index followed by the strokes as little-endian numbers.
/// A folder of eleven thousand small files is slow to install and wasteful on disk.
/// The index is searched where it lies, so a pack built into the program is never copied.
struct Pack {
    bytes: Cow<'static, [u8]>,
    count: usize,
}

impl Pack {
    fn read(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Self::check(Cow::Owned(bytes)).with_context(|| format!("{} is damaged", path.display()))
    }

    #[cfg(test)]
    fn parse(bytes: &[u8]) -> Result<Self> {
        Self::check(Cow::Owned(bytes.to_vec()))
    }

    fn parse_static(bytes: &'static [u8]) -> Result<Self> {
        Self::check(Cow::Borrowed(bytes))
    }

    fn check(bytes: Cow<'static, [u8]>) -> Result<Self> {
        let header = bytes.get(..12).context("too short")?;
        anyhow::ensure!(&header[..8] == PACK_MAGIC, "not a glyph pack");
        let count = u32::from_le_bytes(header[8..12].try_into()?) as usize;
        let table_end = count.checked_mul(8).and_then(|n| n.checked_add(12)).context("index cut short")?;
        anyhow::ensure!(bytes.len() >= table_end, "index cut short");
        Ok(Self { bytes, count })
    }

    /// The character and where its strokes start, of entry `k` in the index.
    fn entry(&self, k: usize) -> (u32, usize) {
        let e = &self.bytes[12 + k * 8..12 + k * 8 + 8];
        (u32::from_le_bytes([e[0], e[1], e[2], e[3]]), u32::from_le_bytes([e[4], e[5], e[6], e[7]]) as usize)
    }

    fn get(&self, ch: char) -> Option<Vec<Vec<[f32; 2]>>> {
        let (mut low, mut high) = (0, self.count);
        let mut at = None;
        while low < high {
            let middle = low + (high - low) / 2;
            let (code, start) = self.entry(middle);
            match code.cmp(&(ch as u32)) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => {
                    at = Some(start);
                    break;
                }
            }
        }
        let mut cursor = self.bytes.get(12 + self.count * 8 + at?..)?;
        let take_u16 = |c: &mut &[u8]| -> Option<u16> {
            let (head, rest) = c.split_first_chunk::<2>()?;
            *c = rest;
            Some(u16::from_le_bytes(*head))
        };
        let strokes = take_u16(&mut cursor)?;
        let mut out = Vec::with_capacity(strokes as usize);
        for _ in 0..strokes {
            let points = take_u16(&mut cursor)?;
            let mut stroke = Vec::with_capacity(points as usize);
            for _ in 0..points {
                let (head, rest) = cursor.split_first_chunk::<8>()?;
                cursor = rest;
                stroke.push([f32::from_le_bytes([head[0], head[1], head[2], head[3]]), f32::from_le_bytes([head[4], head[5], head[6], head[7]])]);
            }
            out.push(stroke);
        }
        Some(out)
    }
}

/// Build a pack from the folder `alcyo-tools fetch glyphs` generates. Returns how many characters it holds.
pub fn write_pack(dir: &Path, out: &Path) -> Result<usize> {
    write_pack_of(dir, out, None)
}

/// As [`write_pack`], keeping only the characters in `only` when given.
pub fn write_pack_of(dir: &Path, out: &Path, only: Option<&std::collections::HashSet<char>>) -> Result<usize> {
    let mut entries: Vec<(u32, Vec<Vec<[f32; 2]>>)> = vec![];
    for file in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = file?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let mut chars = stem.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else { continue };
        if only.is_some_and(|keep| !keep.contains(&ch)) {
            continue;
        }
        let medians: Vec<Vec<[f32; 2]>> = serde_json::from_slice(&std::fs::read(&path)?).with_context(|| format!("parsing {}", path.display()))?;
        entries.push((ch as u32, medians));
    }
    entries.sort_by_key(|e| e.0);
    let mut data = vec![];
    let mut index = Vec::with_capacity(entries.len() * 8);
    for (ch, medians) in &entries {
        index.extend_from_slice(&ch.to_le_bytes());
        index.extend_from_slice(&u32::try_from(data.len())?.to_le_bytes());
        data.extend_from_slice(&u16::try_from(medians.len())?.to_le_bytes());
        for stroke in medians {
            data.extend_from_slice(&u16::try_from(stroke.len())?.to_le_bytes());
            for p in stroke {
                data.extend_from_slice(&p[0].to_le_bytes());
                data.extend_from_slice(&p[1].to_le_bytes());
            }
        }
    }
    let mut bytes = Vec::with_capacity(12 + index.len() + data.len());
    bytes.extend_from_slice(PACK_MAGIC);
    bytes.extend_from_slice(&u32::try_from(entries.len())?.to_le_bytes());
    bytes.extend_from_slice(&index);
    bytes.extend_from_slice(&data);
    std::fs::write(out, bytes).with_context(|| format!("writing {}", out.display()))?;
    Ok(entries.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_returns_exactly_what_went_in_and_rejects_damage() {
        let dir = std::env::temp_dir().join(format!("alcyo-glyphs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("甲.json"), "[[[108,472],[180.5,470]],[[261,814]]]").unwrap();
        std::fs::write(dir.join("乙.json"), "[[[1,-18]]]").unwrap();
        std::fs::write(dir.join("ARPHICPL.TXT"), "not a glyph").unwrap();
        std::fs::write(dir.join("not-one-character.json"), "[]").unwrap();
        let out = dir.join("glyphs.pack");
        assert_eq!(write_pack(&dir, &out).unwrap(), 2);
        let pack = Pack::read(&out).unwrap();
        assert_eq!(pack.get('甲').unwrap(), read_medians(&dir, '甲').unwrap());
        assert_eq!(pack.get('乙').unwrap(), [[[1.0, -18.0]]]);
        assert_eq!(pack.get('丙'), None);
        let mut glyphs = Glyphs::load(HanziSource::Pack(out.clone())).unwrap();
        assert_eq!(glyphs.get('甲').unwrap().strokes.len(), 2);
        assert!(glyphs.get('A').unwrap().latin, "Latin is built in");
        assert!(glyphs.get('あ').is_some(), "kana is built in");
        assert!(Pack::parse(&[b"BCGLYPH1".as_slice(), &[0xff; 4]].concat()).is_err());
        assert!(Pack::parse(b"nonsense").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Shouji's strokes stand in for the standard ones only where it has the character, read in place;
    /// everything else stays as it was, and turning it off writes the standard strokes again.
    #[test]
    fn shouji_writes_only_the_chinese_it_has_and_turns_off_cleanly() {
        let dir = std::env::temp_dir().join(format!("alcyo-shouji-{}", std::process::id()));
        let (standard_dir, shouji_dir) = (dir.join("standard"), dir.join("shouji"));
        std::fs::create_dir_all(&standard_dir).unwrap();
        std::fs::create_dir_all(&shouji_dir).unwrap();
        std::fs::write(standard_dir.join("甲.json"), "[[[100,800],[900,800]],[[500,850],[500,0]]]").unwrap();
        std::fs::write(standard_dir.join("乙.json"), "[[[100,800],[800,700],[300,100]]]").unwrap();
        std::fs::write(shouji_dir.join("甲.json"), "[[[120,780],[500,820],[880,760]]]").unwrap();
        let (standard_pack, shouji_pack) = (dir.join("standard.pack"), dir.join("shouji.pack"));
        write_pack(&standard_dir, &standard_pack).unwrap();
        write_pack(&shouji_dir, &shouji_pack).unwrap();
        let bytes: &'static [u8] = Box::leak(std::fs::read(&shouji_pack).unwrap().into_boxed_slice());
        let pack: &'static Pack = Box::leak(Box::new(Pack::parse_static(bytes).unwrap()));
        assert!(matches!(pack.bytes, Cow::Borrowed(_)), "read where it lies, not copied");

        let mut glyphs = Glyphs::load(HanziSource::Pack(standard_pack.clone())).unwrap();
        glyphs.set_messy(0.4);
        let standard = glyphs.get('甲').unwrap();
        let plain_yi = glyphs.get('乙').unwrap();
        assert_eq!(standard.strokes.len(), 2);
        glyphs.use_shouji(Some(pack));
        assert!(glyphs.shouji());
        let hand = glyphs.get('甲').unwrap();
        assert_eq!((hand.strokes.len(), hand.strokes[0].len()), (1, 3), "Shouji's 甲, not the one looked up before");
        assert_eq!((hand.advance, hand.latin), (standard.advance, standard.latin), "as wide as the standard one");
        assert_eq!(glyphs.get('乙').unwrap().strokes, plain_yi.strokes, "a character Shouji lacks keeps its strokes");
        assert!(glyphs.get('A').unwrap().latin && glyphs.get('，').is_some() && glyphs.get('あ').is_some());
        assert_eq!(glyphs.messy(), 0.4, "the messiness stays");
        glyphs.use_shouji(None);
        assert_eq!(glyphs.get('甲').unwrap().strokes, standard.strokes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// In a font, every character it has is its outline, filled; only one it lacks is written otherwise (Shouji's
    /// strokes, then the standard ones), and the rest of the line stays in the font. A local font not brought in
    /// writes as the default one; English stays the board's own unless a Latin font is chosen.
    #[cfg(feature = "hands")]
    #[test]
    fn a_font_writes_what_it_has_and_only_what_it_lacks_falls_back() {
        let dir = std::env::temp_dir().join(format!("alcyo-hand-fallback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // U+4DB5, in Extension A: not in 志莽行书, so it stands for a character the font lacks.
        std::fs::write(dir.join("䶵.json"), "[[[100,800],[900,800]]]").unwrap();
        let writing = Writing { chinese: Hand::Font(Face::ZhiMang), ..Writing::default() };
        let mut glyphs = Glyphs::load(HanziSource::Directory(dir.clone()).with_writing(writing)).unwrap();
        assert_eq!(glyphs.face(), Some(Face::ZhiMang));
        for ch in "会议记录".chars() {
            assert!(glyphs.get(ch).unwrap().filled, "{ch}");
        }
        let lacked = glyphs.get('䶵').unwrap();
        assert!(!lacked.filled && lacked.strokes.len() == 1 && lacked.advance == 1.0, "in strokes, as wide");
        assert!(glyphs.get('会').unwrap().filled, "and the next is in the font again");
        assert!(!glyphs.get('A').unwrap().filled, "English in the board's own letters");
        glyphs.set_writing(Writing { latin: Some(Face::Kalam), ..writing });
        let a = glyphs.get('A').unwrap();
        assert!(a.filled && a.latin);
        glyphs.set_writing(Writing { chinese: Hand::Font(Face::Huayang), ..Writing::default() });
        assert_eq!(glyphs.face(), Some(Face::ZhiMang), "a font not on this device writes as the default");
        glyphs.set_writing(Writing::default());
        assert!(glyphs.face().is_none() && !glyphs.get('䶵').unwrap().filled && !glyphs.get('A').unwrap().filled);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A Chinese character no hand has, in no strokes either, is written whole in a font built in, as wide as any
    /// other, whatever the hand: 𠮷 in LXGW WenKai, 𠅘 in Yozai, one beyond extension G too. Strokes it has are kept,
    /// and nothing that is not Chinese is looked for there.
    #[cfg(feature = "hands")]
    #[test]
    fn a_character_no_hand_has_is_written_in_a_font_built_in_rather_than_left_out() {
        let dir = std::env::temp_dir().join(format!("alcyo-hand-spare-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("䶵.json"), "[[[100,800],[900,800]]]").unwrap();
        for chinese in [Hand::Standard, Hand::Shouji, Hand::Font(Face::ZhiMang)] {
            let mut glyphs = Glyphs::load(HanziSource::Directory(dir.clone()).with_writing(Writing { chinese, ..Writing::default() })).unwrap();
            for ch in ['𠮷', '𠅘', '\u{3340A}'] {
                let g = glyphs.get(ch).unwrap_or_else(|| panic!("{ch} in {chinese:?}"));
                assert!(g.filled && g.advance == 1.0 && !g.latin && g.strokes.len() == 1, "{ch} in {chinese:?}");
            }
            assert!(!glyphs.get('䶵').unwrap().filled, "its strokes are kept");
            for ch in ['\u{1D300}', '\u{E000}'] {
                assert!(glyphs.get(ch).is_none(), "{ch:?} is not Chinese");
            }
            assert!(!glyphs.get(' ').unwrap().filled && !glyphs.get('A').unwrap().filled, "the board's own");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Kana and Hangul follow the text, not the country: in a font that has them, its own outline, as wide as the
    /// strokes were; in one that lacks them (志莽行书), in Shouji or Standard, kana in their own strokes and Hangul
    /// in WenKai, the last to have it. Punctuation stays the board's own. Changing the font writes them again in the
    /// new one, nothing kept from the old.
    #[cfg(feature = "hands")]
    #[test]
    fn kana_and_hangul_are_written_in_the_font_that_has_them() {
        let dir = std::env::temp_dir().join(format!("alcyo-hand-kana-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let load = |chinese| Glyphs::load(HanziSource::Directory(dir.clone()).with_writing(Writing { chinese, ..Writing::default() })).unwrap();
        let kana = |g: &Glyphs| g.kana.get(&'あ').cloned().unwrap();
        for chinese in [Hand::Standard, Hand::Shouji, Hand::Font(Face::ZhiMang)] {
            let mut glyphs = load(chinese);
            assert!(Arc::ptr_eq(&glyphs.get('あ').unwrap(), &kana(&glyphs)), "kana in their strokes in {chinese:?}");
            assert!(!glyphs.get('ア').unwrap().filled);
            let ko = glyphs.get('썏').unwrap_or_else(|| panic!("Hangul in {chinese:?}"));
            assert!(ko.filled && ko.advance == 1.0 && !ko.latin, "in WenKai");
        }
        let mut glyphs = load(Hand::Font(Face::WenKai));
        for ch in "あアー한글썏".chars() {
            let g = glyphs.get(ch).unwrap();
            assert!(g.filled && g.advance == 1.0 && !g.latin && g.strokes.len() == 1, "{ch} in WenKai");
        }
        assert!(!glyphs.get('。').unwrap().filled && !glyphs.get('、').unwrap().filled, "punctuation the board's own");
        let wenkai = glyphs.get('あ').unwrap();
        glyphs.set_writing(Writing { chinese: Hand::Font(Face::Yozai), ..Writing::default() });
        let yozai = glyphs.get('あ').unwrap();
        assert!(yozai.filled && !Arc::ptr_eq(&yozai, &wenkai) && yozai.strokes != wenkai.strokes, "Yozai's own");
        let ko = glyphs.get('한').unwrap();
        assert!(ko.filled && ko.strokes == spare('한').unwrap().strokes, "Yozai has no Hangul: WenKai's");
        glyphs.set_writing(Writing::default());
        assert!(Arc::ptr_eq(&glyphs.get('あ').unwrap(), &kana(&glyphs)), "back to the strokes");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_writing_wraps_the_source_once_and_comes_off_again() {
        let both = Writing { chinese: Hand::Shouji, mono: true, ..Writing::default() };
        let on = HanziSource::Directory("hanzi".into()).with_writing(Writing { chinese: Hand::Shouji, ..Writing::default() }).with_writing(both);
        assert_eq!(on.writing(), both);
        assert!(matches!(&on, HanziSource::Chosen(inner, _) if matches!(**inner, HanziSource::Directory(_))));
        assert!(matches!(on.base(), HanziSource::Directory(_)));
        let off = on.with_writing(Writing::default());
        assert!(off.writing() == Writing::default() && matches!(off, HanziSource::Directory(_)));
        let mut glyphs = Glyphs::load(HanziSource::Directory(std::env::temp_dir().join("alcyo-no-glyphs")).with_writing(Writing { mono: true, ..Writing::default() })).unwrap();
        assert!(glyphs.mono() && glyphs.paper() == 0xff_ff_ff);
        glyphs.set_writing(Writing::default());
        assert!(!glyphs.mono() && glyphs.paper() == crate::compose::PAPER);
        // These tests are built without the strokes in the program: then the standard ones are used.
        #[cfg(not(feature = "shouji"))]
        {
            let glyphs = Glyphs::load(HanziSource::Directory(std::env::temp_dir().join("alcyo-no-glyphs")).with_writing(Writing { chinese: Hand::Shouji, ..Writing::default() })).unwrap();
            assert!(!glyphs.shouji() && glyphs.writing().chinese == Hand::Shouji);
        }
    }

    /// The pack the app is built with, read from the repository when these tests are built without it
    /// (`cargo test -p alcyo-board`), so a release never ships one not checked: whole at its length
    /// (docs/fonts-and-credits.md), sorted, every character with strokes of two points or more inside its square,
    /// and, built in (`--features shouji`), the common characters there.
    #[test]
    fn the_built_in_shouji_pack_is_whole() {
        #[cfg(feature = "shouji")]
        let pack = shouji().expect("assets/glyphs/shouji.pack reads");
        #[cfg(feature = "shouji")]
        assert!(matches!(pack.bytes, Cow::Borrowed(_)));
        #[cfg(not(feature = "shouji"))]
        let pack = &Pack::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/glyphs/shouji.pack")).expect("assets/glyphs/shouji.pack reads");
        assert_eq!((pack.bytes.len(), pack.count), (9_204_608, 21_572), "the pack's length and characters");
        let mut last = 0;
        for k in 0..pack.count {
            let (code, _) = pack.entry(k);
            assert!(code > last && (0x3400..=0x9fff).contains(&code), "U+{code:04X} out of order or not Chinese");
            last = code;
            let ch = char::from_u32(code).unwrap();
            let strokes = pack.get(ch).unwrap_or_else(|| panic!("{ch} cut short"));
            assert!(!strokes.is_empty(), "{ch} has no strokes");
            for s in &strokes {
                assert!(s.len() >= 2, "{ch} has a stroke of one point");
                assert!(s.iter().all(|p| (-40.0..=1064.0).contains(&p[0]) && (-164.0..=940.0).contains(&p[1])), "{ch} leaves its square");
            }
        }
        #[cfg(feature = "shouji")]
        {
            let mut glyphs = Glyphs::load(HanziSource::Directory(std::env::temp_dir().join("alcyo-no-glyphs")).with_writing(Writing { chinese: Hand::Shouji, ..Writing::default() })).unwrap();
            assert!(glyphs.shouji());
            for ch in "会议板书手记會議書記".chars() {
                assert!(glyphs.get(ch).is_some_and(|g| !g.strokes.is_empty()), "{ch}");
            }
        }
    }

    /// The English strokes run as a hand writes them (scripts/excalifont-strokes.py puts them so): a line
    /// across goes left to right, a line down goes top to bottom, and a letter is not left in pieces.
    #[test]
    fn english_strokes_run_the_way_a_hand_writes() {
        let table: HashMap<String, Glyph> = serde_json::from_str(include_str!("../../../assets/glyphs/handwritten.json")).unwrap();
        let length = |s: &Stroke| s.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f32>();
        let mut wrong = vec![];
        for (ch, g) in &table {
            for s in g.strokes.iter().filter(|s| s.len() >= 2 && length(s) >= 0.1) {
                let (a, b) = (s[0], s[s.len() - 1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                if dx.hypot(dy) < 0.2 * length(s) {
                    continue; // a loop
                }
                if (dx.abs() > 2.0 * dy.abs() && dx < 0.0) || (dy.abs() > 2.0 * dx.abs() && dy < 0.0) {
                    wrong.push(ch.clone());
                }
            }
        }
        assert!(wrong.is_empty(), "strokes running backwards in {wrong:?}");
        let count = |ch: &str| table[ch].strokes.len();
        for (ch, n) in [("A", 3), ("E", 3), ("H", 3), ("O", 1), ("X", 2), ("a", 1), ("e", 1), ("i", 2), ("m", 3), ("x", 2)] {
            assert_eq!(count(ch), n, "strokes in {ch}");
        }
        // The dot of an i is written last.
        assert!(table["i"].strokes[1][0][1] < table["i"].strokes[0][0][1]);
    }

    /// The pen writes the letters of the interface's European languages, and an accent after its letter.
    #[test]
    fn accented_and_cyrillic_letters_are_written_and_an_accent_comes_last() {
        let mut glyphs = Glyphs::load(HanziSource::Directory(std::env::temp_dir().join("alcyo-no-glyphs"))).unwrap();
        let words = "Reunión veröffentlichen français coração perché Привет встреча ёж Ünïcödé ¿Qué? «да» “so” it’s €5 łódź Čeština ğış";
        let missing: String = words.chars().filter(|c| !c.is_whitespace() && glyphs.get(*c).is_none()).collect();
        assert_eq!(missing, "");
        let top = |s: &Stroke| s.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        let bottom = |s: &Stroke| s.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        for (accented, plain) in [('é', 'e'), ('ñ', 'n'), ('ü', 'u'), ('Ö', 'O'), ('й', 'и'), ('ё', 'е'), ('č', 'c'), ('É', 'E')] {
            let (with, without) = (glyphs.get(accented).unwrap(), glyphs.get(plain).unwrap());
            assert!(with.latin, "{accented} is as heavy as English");
            assert!(with.strokes.len() > without.strokes.len(), "{accented} has its accent");
            let letter_top = with.strokes[..without.strokes.len()].iter().map(top).fold(f32::MAX, f32::min);
            for mark in &with.strokes[without.strokes.len()..] {
                assert!(bottom(mark) < letter_top + 0.03, "the accent of {accented} is above its letter and after it");
            }
        }
    }
}
