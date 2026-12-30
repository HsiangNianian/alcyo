//! Where the text fields are on screen, for Scribble (scribble.rs): handwriting with the Apple Pencil in a field.
//!
//! The app draws every field itself in one view, so UIKit cannot find them: each field says here, as it is
//! drawn, where it is and whether it is focused, under a number that stays the same from frame to frame. UIKit
//! asks which fields are under the Pencil, where one is and whether it is focused; the board asks whether a
//! stroke that starts at a point belongs to a field, so handwriting there is not drawn on the board.
//!
//! Nothing here knows GPUI or UIKit, so it is tested on any machine. What is on top at a point is told by the
//! caller (`visible`), which knows what covers what.

/// A rectangle in the window's points, the same space UIKit's view and GPUI's window measure in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_empty(&self) -> bool {
        !(self.w > 0.0 && self.h > 0.0)
    }

    pub fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Grown by `d` on every side.
    pub fn inflate(&self, d: f32) -> Self {
        Self::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    /// The point inside this rectangle closest to `(x, y)`.
    pub fn clamp(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x.clamp(self.x, self.x + self.w.max(0.0)), y.clamp(self.y, self.y + self.h.max(0.0)))
    }

    /// What two rectangles share, empty when nothing.
    pub fn intersect(&self, other: &Rect) -> Rect {
        let (x0, y0) = (self.x.max(other.x), self.y.max(other.y));
        let (x1, y1) = ((self.x + self.w).min(other.x + other.w), (self.y + self.h).min(other.y + other.h));
        Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        !self.intersect(other).is_empty()
    }
}

/// How far outside a field the Pencil may start and still write into it: Scribble takes writing that starts a
/// little outside, as it does around a system text field.
pub const PAD: f32 = 14.0;
/// Around a field that already has focus, strokes that begin slightly further out still belong to it before
/// UIKit calls `willBeginWriting`.
pub const FOCUSED_PAD: f32 = 24.0;
/// While the Pencil is writing into a field, how far around it the next strokes still belong to it: a word runs
/// over a short field's edges, and the strokes that make it must not land on the board.
pub const WRITING_PAD: f32 = 48.0;

/// A field that can be written into.
#[derive(Debug)]
pub struct Element<T> {
    /// Stays the same while the field is shown, frame after frame.
    pub id: u64,
    /// Where it is, as far as it is visible (cut by what scrolls it).
    pub frame: Rect,
    pub focused: bool,
    /// The field changes when focused (a label that turns into a field), so UIKit should wait for the writer to
    /// pause before focusing it, rather than move it under the Pencil.
    pub delay_focus: bool,
    /// The order it was last drawn in: one drawn later is on top.
    order: u64,
    pub data: T,
}

#[derive(Debug)]
pub struct Registry<T> {
    elements: Vec<Element<T>>,
    order: u64,
    writing: Option<u64>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Self { elements: Vec::new(), order: 0, writing: None }
    }
}

/// So many fields are never on screen at once; past it, those drawn longest ago are forgotten.
const MAX_ELEMENTS: usize = 256;

impl<T> Registry<T> {
    /// A field is drawn at `frame`. Drawn again, it takes its new place and goes on top of those drawn before it.
    /// A field with nothing visible is taken off: it cannot be written into.
    pub fn register(&mut self, id: u64, frame: Rect, focused: bool, delay_focus: bool, data: T) {
        self.elements.retain(|e| e.id != id);
        if frame.is_empty() {
            return;
        }
        if focused {
            // One field has the focus: another said so in an earlier frame and has not been drawn since.
            for e in &mut self.elements {
                e.focused = false;
            }
        }
        self.order += 1;
        self.elements.push(Element { id, frame, focused, delay_focus, order: self.order, data });
        if self.elements.len() > MAX_ELEMENTS {
            // Kept in the order drawn: the first is the oldest.
            self.elements.remove(0);
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.elements.retain(|e| e.id != id);
        if self.writing == Some(id) {
            self.writing = None;
        }
    }

    pub fn get(&self, id: u64) -> Option<&Element<T>> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// Where a field is; UIKit asks for one it was told of, which may have gone since: then nowhere.
    pub fn frame(&self, id: u64) -> Rect {
        self.get(id).map_or_else(Rect::default, |e| e.frame)
    }

    pub fn is_focused(&self, id: u64) -> bool {
        self.get(id).is_some_and(|e| e.focused)
    }

    pub fn focused(&self) -> Option<u64> {
        self.elements.iter().find(|e| e.focused).map(|e| e.id)
    }

    pub fn delays_focus(&self, id: u64) -> bool {
        self.get(id).is_some_and(|e| e.delay_focus)
    }

    /// The Pencil began writing into a field, until `finish_writing`.
    pub fn begin_writing(&mut self, id: u64) {
        self.writing = Some(id);
    }

    pub fn finish_writing(&mut self, id: u64) {
        if self.writing == Some(id) {
            self.writing = None;
        }
    }

    pub fn writing(&self) -> Option<u64> {
        self.writing
    }

    /// How far around a field a stroke still goes to it.
    fn reach(&self, e: &Element<T>) -> Rect {
        let pad = if self.writing == Some(e.id) {
            WRITING_PAD
        } else if e.focused {
            FOCUSED_PAD
        } else {
            PAD
        };
        e.frame.inflate(pad)
    }

    /// The field a stroke starting at `point` writes into, if any: the topmost one within reach that is not
    /// covered there. `visible(element, probe)` says whether the element is the one on top at `probe`, a point
    /// inside its frame (the point itself, or the closest one in the frame when the point is just outside).
    pub fn at(&self, point: (f32, f32), visible: impl Fn(&Element<T>, (f32, f32)) -> bool) -> Option<u64> {
        let mut near: Vec<&Element<T>> = self.elements.iter().filter(|e| self.reach(e).contains(point)).collect();
        // The one being written into first, so the rest of a word goes on into it; then the topmost.
        near.sort_by_key(|e| (self.writing != Some(e.id), std::cmp::Reverse(e.order)));
        near.into_iter().find(|e| visible(e, e.frame.clamp(point))).map(|e| e.id)
    }

    /// The fields UIKit may write into when the Pencil is in `rect`, the area it is writing in. Tries the center
    /// first (matching `at`); if none claims the center, allows a field whose frame intersects `rect` (or a
    /// focused/writing field whose reach intersects `rect`) so handwriting overlapping a pill's edge still lands
    /// inside it while board strokes beside unfocused fields stay on the board.
    pub fn in_rect(&self, rect: Rect, visible: impl Fn(&Element<T>, (f32, f32)) -> bool) -> Vec<u64> {
        if let Some(id) = self.at(rect.center(), &visible) {
            return vec![id];
        }
        let mut hits: Vec<&Element<T>> = self
            .elements
            .iter()
            .filter(|e| e.frame.intersects(&rect) || ((self.writing == Some(e.id) || e.focused) && self.reach(e).intersects(&rect)))
            .collect();
        hits.sort_by_key(|e| (self.writing != Some(e.id), !e.focused, std::cmp::Reverse(e.order)));
        hits.into_iter()
            .find(|e| {
                let shared = e.frame.intersect(&rect);
                let probe = if !shared.is_empty() { shared.center() } else { e.frame.clamp(rect.center()) };
                visible(e, probe)
            })
            .map(|e| e.id)
            .into_iter()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(_: &Element<()>, _: (f32, f32)) -> bool {
        true
    }

    fn registry() -> Registry<()> {
        let mut r = Registry::default();
        // A search field across the top, a name field below it.
        r.register(1, Rect::new(100.0, 20.0, 300.0, 40.0), false, false, ());
        r.register(2, Rect::new(100.0, 200.0, 200.0, 32.0), true, false, ());
        r
    }

    #[test]
    fn frames_follow_the_last_draw() {
        let mut r = registry();
        assert_eq!(r.frame(1), Rect::new(100.0, 20.0, 300.0, 40.0));
        r.register(1, Rect::new(100.0, 60.0, 300.0, 40.0), false, false, ());
        assert_eq!(r.frame(1), Rect::new(100.0, 60.0, 300.0, 40.0));
        assert_eq!(r.len(), 2);
        // A field UIKit was told of and that has gone is nowhere.
        assert_eq!(r.frame(9), Rect::default());
        // Scrolled out of sight, it is taken off.
        r.register(1, Rect::new(100.0, 60.0, 300.0, 0.0), false, false, ());
        assert!(r.get(1).is_none());
        assert_eq!(r.at((150.0, 80.0), all), None);
    }

    #[test]
    fn one_field_has_the_focus() {
        let mut r = registry();
        assert!(r.is_focused(2));
        assert!(!r.is_focused(1));
        r.register(1, Rect::new(100.0, 20.0, 300.0, 40.0), true, false, ());
        assert!(r.is_focused(1));
        assert!(!r.is_focused(2), "the field focused before is not any more");
        assert_eq!(r.focused(), Some(1));
        r.register(1, Rect::new(100.0, 20.0, 300.0, 40.0), false, false, ());
        assert_eq!(r.focused(), None);
        assert!(!r.is_focused(7));
    }

    #[test]
    fn a_stroke_on_a_field_or_just_outside_it_writes_there() {
        let r = registry();
        assert_eq!(r.at((150.0, 40.0), all), Some(1));
        assert_eq!(r.at((100.0 - PAD + 1.0, 40.0), all), Some(1));
        assert_eq!(r.at((150.0, 215.0), all), Some(2));
    }

    #[test]
    fn a_stroke_on_the_board_beside_a_field_stays_on_the_board() {
        let r = registry();
        assert_eq!(r.at((100.0 - PAD - 1.0, 40.0), all), None);
        assert_eq!(r.at((150.0, 120.0), all), None);
        assert_eq!(r.at((600.0, 600.0), all), None);
        // UIKit is offered nothing there either (unfocused field 1 ends at y=60, rect is y=100..140).
        assert!(r.in_rect(Rect::new(130.0, 100.0, 40.0, 40.0), all).is_empty());
        assert_eq!(r.in_rect(Rect::new(130.0, 20.0, 40.0, 40.0), all), vec![1]);
    }

    #[test]
    fn focused_field_has_wider_reach_before_writing_begins() {
        let r = registry();
        // Field 2 is focused at x=100..300, y=200..232. Outside PAD (14) but inside FOCUSED_PAD (24).
        assert_eq!(r.at((300.0 + PAD + 4.0, 215.0), all), Some(2));
        assert_eq!(r.at((300.0 + FOCUSED_PAD + 1.0, 215.0), all), None);
        // Unfocused field 1 stays at PAD.
        assert_eq!(r.at((400.0 + PAD + 4.0, 40.0), all), None);
    }

    #[test]
    fn in_rect_catches_overlapping_field_even_when_center_is_outside_pad() {
        let r = registry();
        // Rect overlaps unfocused field 1 (x=100..400, y=20..60) along its top edge, but its center is at y=5
        // (15pt above field 1, outside PAD=14).
        let rect = Rect::new(140.0, -15.0, 40.0, 40.0);
        assert_eq!(r.at(rect.center(), all), None);
        assert_eq!(r.in_rect(rect, all), vec![1]);
        // A rect near (not overlapping) unfocused field 1 whose center is outside PAD stays empty.
        assert!(r.in_rect(Rect::new(140.0, 62.0, 40.0, 30.0), all).is_empty());
    }

    #[test]
    fn in_rect_catches_focused_reach_overlap() {
        let r = registry();
        // Field 2 is focused at y=200..232; reach extends to y=176..256.
        let rect = Rect::new(140.0, 140.0, 40.0, 40.0); // bottom is 180, overlaps focused reach 176
        assert_eq!(r.in_rect(rect, all), vec![2]);
    }

    #[test]
    fn a_covered_field_is_not_written_into() {
        let r = registry();
        // A sheet over the search field: what is under it is not on top.
        let covered = |e: &Element<()>, _: (f32, f32)| e.id != 1;
        assert_eq!(r.at((150.0, 40.0), covered), None);
        assert_eq!(r.at((150.0, 215.0), covered), Some(2));
    }

    #[test]
    fn visibility_is_asked_inside_the_field() {
        let r = registry();
        let probed = std::cell::Cell::new((0.0, 0.0));
        r.at((95.0, 10.0), |_, p| {
            probed.set(p);
            true
        });
        assert_eq!(probed.get(), (100.0, 20.0));
    }

    #[test]
    fn the_field_drawn_last_is_on_top() {
        let mut r = registry();
        // A popover field drawn over the search field.
        r.register(3, Rect::new(120.0, 30.0, 100.0, 30.0), false, false, ());
        assert_eq!(r.at((150.0, 40.0), all), Some(3));
        // Drawn again, the search field is on top once more.
        r.register(1, Rect::new(100.0, 20.0, 300.0, 40.0), false, false, ());
        assert_eq!(r.at((150.0, 40.0), all), Some(1));
    }

    #[test]
    fn writing_reaches_further_until_it_finishes() {
        let mut r = registry();
        let past_the_end = (300.0 + 30.0, 215.0);
        assert_eq!(r.at(past_the_end, all), None);
        r.begin_writing(2);
        assert_eq!(r.writing(), Some(2));
        assert_eq!(r.at(past_the_end, all), Some(2));
        // Another field's end does not stop the word.
        r.finish_writing(1);
        assert_eq!(r.writing(), Some(2));
        r.finish_writing(2);
        assert_eq!(r.at(past_the_end, all), None);
        r.begin_writing(2);
        r.remove(2);
        assert_eq!(r.writing(), None);
    }

    #[test]
    fn delayed_focus_is_per_field() {
        let mut r = registry();
        r.register(4, Rect::new(10.0, 300.0, 100.0, 20.0), false, true, ());
        assert!(r.delays_focus(4));
        assert!(!r.delays_focus(1));
        assert!(!r.delays_focus(99));
    }

    #[test]
    fn old_fields_are_forgotten() {
        let mut r = Registry::default();
        for id in 0..(MAX_ELEMENTS as u64 + 10) {
            r.register(id, Rect::new(0.0, id as f32, 10.0, 1.0), false, false, ());
        }
        assert_eq!(r.len(), MAX_ELEMENTS);
        assert!(r.get(0).is_none());
        assert!(r.get(MAX_ELEMENTS as u64 + 9).is_some());
    }

    #[test]
    fn rects() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(a.intersect(&Rect::new(5.0, 5.0, 10.0, 10.0)), Rect::new(5.0, 5.0, 5.0, 5.0));
        assert!(a.intersects(&Rect::new(5.0, 5.0, 10.0, 10.0)));
        assert!(a.intersect(&Rect::new(20.0, 0.0, 5.0, 5.0)).is_empty());
        assert!(!a.intersects(&Rect::new(20.0, 0.0, 5.0, 5.0)));
        assert_eq!(a.clamp((-3.0, 4.0)), (0.0, 4.0));
        assert_eq!(a.center(), (5.0, 5.0));
        assert!(a.inflate(2.0).contains((-2.0, 12.0)));
    }
}
