//! The board's four fixed built-in handwriting fonts: each character as the font draws it, its outline filled so
//! strokes keep their weight and counters (中, 口, 回) stay open.
//!
//! - Chinese (Hanzi): 平方长安体 (`pingfang-changan.ttf`)
//! - Latin & Cyrillic (English, European languages, Russian): Caveat Regular (`caveat.ttf`, SIL OFL 1.1)
//! - Japanese (Kana always; Kanji when Japanese UI/speech is active): Zen Kurenaido (`zen-kurenaido.ttf`, SIL OFL 1.1)
//! - Korean (Hangul): Hi Melody (`hi-melody.ttf`, SIL OFL 1.1)
//!
//! Each font is compiled in with the `hands` feature, parsed the first time it is needed, and kept in memory for the
//! rest of the run. There is no user font selection or device font import.
//!
//! A character's outline is one closed polygon: each contour closed and joined from the first contour's first point
//! and back along the same line, which preserves each contour's direction under the nonzero fill rule.

// Without the `hands` feature no font is read, and the outline helpers are unused.
#![cfg_attr(not(feature = "hands"), allow(dead_code))]

use crate::glyphs::Pt;

/// One of the board's four fixed built-in handwriting fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// 平方长安体: fixed font for Chinese characters.
    PingFangChangAn,
    /// Caveat Regular: fixed font for Latin, European accents, and Cyrillic (Russian).
    Caveat,
    /// Zen Kurenaido: fixed and only font for Japanese (kana always, kanji when Japanese is active).
    ZenKurenaido,
    /// Hi Melody: fixed font for Korean Hangul.
    HiMelody,
}

impl Face {
    pub const ALL: [Face; 4] = [Face::PingFangChangAn, Face::Caveat, Face::ZenKurenaido, Face::HiMelody];

    pub fn slug(self) -> &'static str {
        match self {
            Face::PingFangChangAn => "pingfang-changan",
            Face::Caveat => "caveat",
            Face::ZenKurenaido => "zen-kurenaido",
            Face::HiMelody => "hi-melody",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Face::PingFangChangAn => "平方长安体",
            Face::Caveat => "Caveat",
            Face::ZenKurenaido => "Zen Kurenaido",
            Face::HiMelody => "Hi Melody",
        }
    }

    /// Calibrated vertical baseline from the top of the em square for each built-in font.
    pub(crate) fn baseline(self) -> f32 {
        match self {
            Face::PingFangChangAn => 0.85,
            Face::Caveat => LATIN_BASELINE,
            Face::ZenKurenaido => 0.88,
            Face::HiMelody => 0.67,
        }
    }
}

/// How far a curve is let stray from the lines it is drawn as, in ems, and the most lines one curve becomes.
const TOLERANCE: f32 = 0.0025;
const MOST_PIECES: u32 = 16;
/// Where the baseline is from the top of a character's square for Caveat Latin/Cyrillic (keeps descenders inside 0..1).
const LATIN_BASELINE: f32 = 0.79;
/// Caveat capitals are scaled to this height in ems (keeps tall accented capitals É/Ё inside 0..1 and aligns with CJK).
const LATIN_CAPITALS: f32 = 0.55;

/// The contours of one glyph, in font units, y up, each closed.
#[derive(Default)]
struct Contours {
    rings: Vec<Vec<Pt>>,
    tolerance: f32,
}

impl Contours {
    fn pieces(&self, bend: f32) -> u32 {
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

/// Move and proportionally scale the polygon into `0..width` × `0..1` only when it reaches outside its box.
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
    let mx = cx.clamp(w / 2.0, (width - w / 2.0).max(w / 2.0));
    let my = cy.clamp(h / 2.0, (1.0 - h / 2.0).max(h / 2.0));
    for p in &mut points {
        *p = [mx + (p[0] - cx) * k, my + (p[1] - cy) * k];
    }
    points
}

/// A parsed built-in font, kept for the rest of the run for lock-free glyph lookups.
pub struct Font {
    #[cfg(feature = "hands")]
    kind: Face,
    #[cfg(feature = "hands")]
    face: ttf_parser::Face<'static>,
}

impl Font {
    /// The font's character as one closed polygon in ems (y down, its square 0..1), or `None` if absent.
    /// CJK characters sit on their calibrated per-font baseline centered in a 1.0-wide square.
    /// Latin/Cyrillic characters take `latin`'s advance so line widths stay stable.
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
            let own = f32::from(self.face.glyph_hor_advance(id).unwrap_or(0)) / em;
            let dx = if own > 0.0 && own < 1.0 { (1.0 - own) * 0.5 } else { 0.0 };
            let baseline = self.kind.baseline();
            return Some(fit(polygon.into_iter().map(|[x, y]| [dx + x / em, baseline - y / em]).collect(), 1.0));
        };
        let capitals = self.face.capital_height().filter(|h| *h > 0).map_or(0.7 * em, f32::from);
        let own = f32::from(self.face.glyph_hor_advance(id).unwrap_or(0));
        let mut k = LATIN_CAPITALS / capitals;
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

/// Return the parsed built-in font for `face`, parsed lazily once per process.
#[cfg(feature = "hands")]
pub fn font(face: Face) -> Option<&'static Font> {
    use std::sync::OnceLock;
    static BUILT_IN: [OnceLock<Option<&'static Font>>; Face::ALL.len()] = [const { OnceLock::new() }; Face::ALL.len()];
    *BUILT_IN[face as usize].get_or_init(|| {
        let bytes: &'static [u8] = match face {
            Face::PingFangChangAn => include_bytes!("../../../assets/fonts/hands/pingfang-changan.ttf"),
            Face::Caveat => include_bytes!("../../../assets/fonts/hands/caveat.ttf"),
            Face::ZenKurenaido => include_bytes!("../../../assets/fonts/hands/zen-kurenaido.ttf"),
            Face::HiMelody => include_bytes!("../../../assets/fonts/hands/hi-melody.ttf"),
        };
        match ttf_parser::Face::parse(bytes, 0) {
            Ok(parsed) => Some(&*Box::leak(Box::new(Font { kind: face, face: parsed }))),
            Err(e) => {
                eprintln!("the {} font is damaged, so it is not used: {e}", face.slug());
                None
            }
        }
    })
}

#[cfg(not(feature = "hands"))]
pub fn font(_: Face) -> Option<&'static Font> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn face_slots_are_contiguous() {
        for (i, face) in Face::ALL.into_iter().enumerate() {
            assert_eq!(face as usize, i, "each font has its own slot");
            assert!(!face.slug().is_empty() && !face.name().is_empty());
        }
    }

    #[test]
    fn rings_join_into_one_polygon_with_its_counters_open() {
        let (outer, inner) = (square(0.0, 0.0, 10.0, true), square(3.0, 3.0, 4.0, false));
        let one = joined(&[outer.clone(), inner.clone()]);
        assert_eq!(one.first(), one.last(), "closed where it starts");
        assert_eq!(one[..5], [outer.as_slice(), &outer[..1]].concat()[..]);
        assert_eq!(one[5..10], [inner.as_slice(), &inner[..1]].concat()[..]);
        assert!((area(&one) - (100.0 - 16.0)).abs() < 1e-3, "counter stays open: {}", area(&one));
        let three = joined(&[outer, inner, square(4.0, 4.0, 2.0, true)]);
        assert!((area(&three) - (100.0 - 16.0 + 4.0)).abs() < 1e-3);
        assert_eq!(joined(&[vec![[0.0, 0.0], [1.0, 1.0]]]), Vec::<Pt>::new());
    }

    #[test]
    fn a_character_that_leaves_its_square_is_drawn_in_the_same_shape() {
        let inside = vec![[0.1, 0.1], [0.9, 0.1], [0.9, 0.9]];
        assert_eq!(fit(inside.clone(), 1.0), inside);
        let tall = fit(vec![[0.2, -0.1], [0.6, -0.1], [0.6, 1.3], [0.2, 1.3]], 1.0);
        let (x0, x1) = (tall.iter().map(|p| p[0]).fold(f32::MAX, f32::min), tall.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
        let (y0, y1) = (tall.iter().map(|p| p[1]).fold(f32::MAX, f32::min), tall.iter().map(|p| p[1]).fold(f32::MIN, f32::max));
        assert!(x0 >= 0.0 && y0 >= -1e-6 && x1 <= 1.0 && y1 <= 1.0 + 1e-6);
        assert!(((x1 - x0) / (y1 - y0) - 0.4 / 1.4).abs() < 1e-4);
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
            let n = pieces(&c) as f32;
            for (i, p) in c.rings[0].iter().enumerate() {
                let t = i as f32 / n;
                assert!((p[1] - 2.0 * (1.0 - t) * t * 1000.0).abs() < 1e-2);
            }
            c.rings = vec![vec![[0.0, 0.0]]];
            c.quad_to(0.5, 0.0, 1.0, 0.0);
            assert_eq!(pieces(&c), 1, "straight curve stays one line");
        }
        let _ = &mut c;
    }

    #[cfg(feature = "hands")]
    #[test]
    fn all_four_built_in_fonts_draw_their_scripts() {
        let check = |face: Face, chars: &[char], latin: Option<f32>| {
            let f = font(face).unwrap_or_else(|| panic!("{} failed to parse", face.slug()));
            let width = latin.unwrap_or(1.0);
            for &ch in chars {
                let p = f.outline(ch, latin).unwrap_or_else(|| panic!("{} missing {ch}", face.slug()));
                assert!(p.iter().all(|q| (-1e-4..=width + 1e-4).contains(&q[0]) && (-1e-4..=1.0001).contains(&q[1])), "{} {ch} out of box", face.slug());
                assert_eq!(p.first(), p.last(), "{} {ch} not closed", face.slug());
            }
        };

        check(Face::PingFangChangAn, &['会', '议', '口', '回', '中'], None);
        let kou = font(Face::PingFangChangAn).unwrap().outline('口', None).unwrap();
        let (x0, x1) = (kou.iter().map(|p| p[0]).fold(f32::MAX, f32::min), kou.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
        let (y0, y1) = (kou.iter().map(|p| p[1]).fold(f32::MAX, f32::min), kou.iter().map(|p| p[1]).fold(f32::MIN, f32::max));
        assert!(area(&kou).abs() < 0.7 * (x1 - x0) * (y1 - y0), "PingFang ChangAn 口 counter should stay open");

        check(Face::Caveat, &['A', 'g', 'x', '0', 'é', 'ü', 'ß', 'П', 'р', 'и', 'в', 'е', 'т', 'Ё', 'я'], Some(0.6));
        check(Face::ZenKurenaido, &['あ', 'ア', 'ー', '会', '議', '設', '計'], None);
        check(Face::HiMelody, &['안', '녕', '한', '썏'], None);
        assert!(font(Face::Caveat).unwrap().outline('会', None).is_none(), "Caveat has no Chinese");
    }

    #[cfg(feature = "hands")]
    #[test]
    fn per_font_baselines_and_centering_prevent_bouncing() {
        let bounds = |face: Face, ch: char, latin: Option<f32>| {
            let p = font(face).unwrap().outline(ch, latin).unwrap();
            let x0 = p.iter().map(|q| q[0]).fold(f32::MAX, f32::min);
            let x1 = p.iter().map(|q| q[0]).fold(f32::MIN, f32::max);
            let y0 = p.iter().map(|q| q[1]).fold(f32::MAX, f32::min);
            let y1 = p.iter().map(|q| q[1]).fold(f32::MIN, f32::max);
            (x0, x1, y0, y1)
        };

        // Caveat Latin & Cyrillic share x-height top with descenders & tall accents cleanly inside 0..1.
        let (_, _, a_top, _) = bounds(Face::Caveat, 'a', Some(0.6));
        for ch in ['g', 'p', 'y', 'р', 'у'] {
            let (_, _, top, bot) = bounds(Face::Caveat, ch, Some(0.6));
            assert!((top - a_top).abs() < 0.04, "Caveat {ch} x-height shifted: {top} vs {a_top}");
            assert!(bot <= 1.0 + 1e-4, "Caveat {ch} descender clipped: {bot}");
        }
        for ch in ['É', 'Ё'] {
            let (_, _, top, _) = bounds(Face::Caveat, ch, Some(0.6));
            assert!(top >= 0.0, "Caveat {ch} accent clipped: {top}");
        }

        // 平方长安体 proportional glyphs are centered optically within the 1.0 square.
        let (kx0, kx1, _, _) = bounds(Face::PingFangChangAn, '口', None);
        assert!((((kx0 + kx1) * 0.5) - 0.5).abs() < 0.12, "PingFang ChangAn 口 off-center: ({kx0}, {kx1})");

        // Hi Melody syllables with and without batchim share consistent top alignment (no clamping bounce).
        let (_, _, geul_top, geul_bot) = bounds(Face::HiMelody, '글', None);
        let (_, _, ui_top, _) = bounds(Face::HiMelody, '의', None);
        let (hx0, hx1, _, _) = bounds(Face::HiMelody, '한', None);
        assert!((geul_top - ui_top).abs() < 0.08, "Hi Melody 글 vs 의 top jumped: {geul_top} vs {ui_top}");
        assert!(geul_bot <= 1.0 + 1e-4, "Hi Melody 글 bottom clipped: {geul_bot}");
        assert!((((hx0 + hx1) * 0.5) - 0.5).abs() < 0.15, "Hi Melody 한 off-center: ({hx0}, {hx1})");
    }
}
