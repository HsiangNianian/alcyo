//! Finished ink as textures. GPUI's path cost grows with total vertices however they are grouped,
//! so strokes are rasterized once on the CPU and only touched tiles are uploaded again.

use alcyo_board::glyphs::Pt;
use gpui_kit::{point, px, size, Bounds, Corners, Pixels, Point, RenderImage, Window};
use image::{Frame, RgbaImage};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

const TILE: i32 = 256;

struct Tile {
    pixels: Pixmap,
    image: Option<Arc<RenderImage>>,
    dirty: bool,
}

pub struct Layer {
    tiles: HashMap<(i32, i32), Tile>,
    pub uploads: usize,
    stale: Vec<Arc<RenderImage>>,
    /// Texture pixels per board unit. Painting at another zoom stretches until a new layer is ready.
    scale: f32,
}

impl Default for Layer {
    fn default() -> Self {
        Self::with_scale(1.0)
    }
}

impl Layer {
    pub fn with_scale(scale: f32) -> Self {
        Self { tiles: HashMap::new(), uploads: 0, stale: vec![], scale }
    }

    /// Give up this layer; the caller drops the returned textures during a paint.
    pub fn release(self) -> Vec<Arc<RenderImage>> {
        let mut images = self.stale;
        images.extend(self.tiles.into_values().filter_map(|tile| tile.image));
        images
    }

    pub fn fill(&mut self, shape: &[Pt], rgb: [u8; 3], alpha: u8) {
        self.fill_where(shape, rgb, alpha, None);
    }

    /// As [`Layer::fill`], on the tiles `only` alone: those [`Layer::wipe`] wiped, painted again.
    pub fn fill_on(&mut self, shape: &[Pt], rgb: [u8; 3], alpha: u8, only: &HashSet<(i32, i32)>) {
        if !only.is_empty() {
            self.fill_where(shape, rgb, alpha, Some(only));
        }
    }

    /// The tiles this layer has that meet any of `areas` (board units, a pixel's margin kept for anti-aliasing): what
    /// is to be painted again there. None is made where there was none: what a sharp rendering around the view does
    /// not cover stays uncovered.
    pub fn tiles_meeting(&self, areas: &[[f32; 4]]) -> HashSet<(i32, i32)> {
        let scale = self.scale;
        let pad = 1.0 / scale;
        let tile_of = |v: f32| ((v * scale).floor() as i32).div_euclid(TILE);
        // Very many (a whole board laid out anew) are taken together, so this never costs their number times the tiles.
        let together;
        let areas = if areas.len() > 64 {
            together = [areas.iter().copied().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).expect("more than 64")];
            &together[..]
        } else {
            areas
        };
        let mut tiles = HashSet::new();
        for a in areas {
            let (xs, ys) = (tile_of(a[0] - pad)..=tile_of(a[2] + pad), tile_of(a[1] - pad)..=tile_of(a[3] + pad));
            let span = (i64::from(*xs.end()) - i64::from(*xs.start()) + 1) * (i64::from(*ys.end()) - i64::from(*ys.start()) + 1);
            if span <= self.tiles.len() as i64 {
                tiles.extend(ys.flat_map(|ty| xs.clone().map(move |tx| (tx, ty))).filter(|k| self.tiles.contains_key(k)));
            } else {
                // A long stroke across the board: the tiles there are, not every place in its bounding box.
                tiles.extend(self.tiles.keys().filter(|(tx, ty)| xs.contains(tx) && ys.contains(ty)));
            }
        }
        tiles
    }

    /// The tiles at `at` taken off, their textures let go on the next paint, to be painted again with
    /// [`Layer::fill_on`]: ink can only come off a tile with all of it. A tile that nothing reaches again is not made
    /// again, so what is rubbed out keeps no memory; every other tile keeps its pixels and its texture.
    pub fn wipe(&mut self, at: &HashSet<(i32, i32)>) {
        for key in at {
            if let Some(tile) = self.tiles.remove(key) {
                self.stale.extend(tile.image);
            }
        }
    }

    /// What `tiles` cover, in board units: what can reach them.
    pub fn area_of_tiles(&self, tiles: &HashSet<(i32, i32)>) -> Option<[f32; 4]> {
        let side = TILE as f32 / self.scale;
        tiles.iter().map(|&(tx, ty)| [tx as f32 * side, ty as f32 * side, (tx + 1) as f32 * side, (ty + 1) as f32 * side]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
    }

    /// What every tile holds, but those with nothing on them: to compare two layers pixel by pixel.
    #[cfg(test)]
    pub fn pixels(&self) -> HashMap<(i32, i32), Vec<u8>> {
        self.tiles.iter().filter(|(_, t)| t.pixels.data().iter().any(|v| *v != 0)).map(|(k, t)| (*k, t.pixels.data().to_vec())).collect()
    }

    fn fill_where(&mut self, shape: &[Pt], rgb: [u8; 3], alpha: u8, only: Option<&HashSet<(i32, i32)>>) {
        let Some(first) = shape.first() else { return };
        let mut b = PathBuilder::new();
        b.move_to(first[0], first[1]);
        for p in &shape[1..] {
            b.line_to(p[0], p[1]);
        }
        b.close();
        let Some(path) = b.finish() else { return };
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], alpha);
        paint.anti_alias = true;
        let area = path.bounds();
        let scale = self.scale;
        let tile_of = |v: f32| ((v * scale).floor() as i32).div_euclid(TILE);
        let pad = 1.0 / scale;
        for ty in tile_of(area.top() - pad)..=tile_of(area.bottom() + pad) {
            for tx in tile_of(area.left() - pad)..=tile_of(area.right() + pad) {
                // Only the tiles the shape reaches, not every tile in its bounding box: a long arrow across
                // a two-hour meeting's board spans most of it, and at twice the scale one such line made
                // 1,600 tiles, 1,514 of them empty, 400 MB before upload, all drawn every frame zoomed out.
                let rect = [(tx * TILE) as f32 / scale - pad, (ty * TILE) as f32 / scale - pad, ((tx + 1) * TILE) as f32 / scale + pad, ((ty + 1) * TILE) as f32 / scale + pad];
                if only.is_some_and(|only| !only.contains(&(tx, ty))) || !reaches(shape, rect) {
                    continue;
                }
                // Made only for a tile nothing has touched yet: most strokes land on one that is there.
                let tile = self.tiles.entry((tx, ty)).or_insert_with(|| Tile { pixels: Pixmap::new(TILE as u32, TILE as u32).expect("a tile has a size"), image: None, dirty: false });
                let at = Transform::from_row(scale, 0.0, 0.0, scale, (-tx * TILE) as f32, (-ty * TILE) as f32);
                tile.pixels.fill_path(&path, &paint, FillRule::Winding, at, None);
                tile.dirty = true;
            }
        }
    }

    /// Forget everything; the old textures leave the GPU atlas on the next paint.
    pub fn clear(&mut self) {
        self.stale.extend(self.tiles.drain().filter_map(|(_, tile)| tile.image));
    }

    /// Paint at `k` screen pixels per board unit, with the board origin at `origin`. Only tiles
    /// inside `clip` are uploaded and drawn, so a large board costs what is on screen.
    pub fn paint(&mut self, window: &mut Window, origin: Point<Pixels>, k: f32, clip: Option<Bounds<Pixels>>) {
        for image in self.stale.drain(..) {
            let _ = window.drop_image(image);
        }
        let side = TILE as f32 / self.scale * k;
        for ((tx, ty), tile) in &mut self.tiles {
            // Both edges round the same way, so neighbouring tiles meet without a hairline.
            let left = (f32::from(origin.x) + *tx as f32 * side).round();
            let top = (f32::from(origin.y) + *ty as f32 * side).round();
            let right = (f32::from(origin.x) + (*tx + 1) as f32 * side).round();
            let bottom = (f32::from(origin.y) + (*ty + 1) as f32 * side).round();
            let bounds: Bounds<Pixels> = Bounds::new(point(px(left), px(top)), size(px(right - left), px(bottom - top)));
            if clip.is_some_and(|c| {
                right < f32::from(c.origin.x) || bottom < f32::from(c.origin.y) || left > f32::from(c.origin.x) + f32::from(c.size.width) || top > f32::from(c.origin.y) + f32::from(c.size.height)
            }) {
                continue;
            }
            if tile.dirty || tile.image.is_none() {
                tile.dirty = false;
                self.uploads += 1;
                if let Some(old) = tile.image.take() {
                    let _ = window.drop_image(old);
                }
                tile.image = Some(Arc::new(to_image(&tile.pixels)));
            }
            let Some(image) = tile.image.clone() else { continue };
            let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
        }
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }
}

/// Whether a closed shape reaches into a rectangle `[left, top, right, bottom]`: an edge crosses it, or the
/// shape surrounds it. A shape wholly inside it has edges inside it, so that is the first case.
fn reaches(shape: &[Pt], rect: [f32; 4]) -> bool {
    let [left, top, right, bottom] = rect;
    let n = shape.len();
    let crosses = (0..n).any(|i| {
        let (a, b) = (shape[i], shape[(i + 1) % n]);
        // Liang–Barsky: clip the segment to the rectangle and see whether anything is left.
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
        for (p, q) in [(-dx, a[0] - left), (dx, right - a[0]), (-dy, a[1] - top), (dy, bottom - a[1])] {
            if p == 0.0 {
                if q < 0.0 {
                    return false;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
                if t0 > t1 {
                    return false;
                }
            }
        }
        true
    });
    crosses || winds_around(shape, [(left + right) / 2.0, (top + bottom) / 2.0])
}

/// Whether a closed shape winds around a point, as tiny-skia's winding fill would paint it.
fn winds_around(shape: &[Pt], at: Pt) -> bool {
    let n = shape.len();
    let mut winding = 0;
    for i in 0..n {
        let (a, b) = (shape[i], shape[(i + 1) % n]);
        let side = (b[0] - a[0]) * (at[1] - a[1]) - (at[0] - a[0]) * (b[1] - a[1]);
        if a[1] <= at[1] {
            if b[1] > at[1] && side > 0.0 {
                winding += 1;
            }
        } else if b[1] <= at[1] && side < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

/// GPUI takes straight-alpha BGRA, while tiny-skia's pixels are premultiplied. Passing them through
/// unchanged applies alpha twice and turns a translucent highlight dark.
fn to_image(pixels: &Pixmap) -> RenderImage {
    let mut raw = pixels.data().to_vec();
    for px in raw.chunks_exact_mut(4) {
        let alpha = u32::from(px[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut px[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
        px.swap(0, 2);
    }
    let buffer = RgbaImage::from_raw(pixels.width(), pixels.height(), raw).expect("tile buffer size");
    RenderImage::new([Frame::new(buffer)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, y: f32, s: f32) -> Vec<Pt> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }

    /// Rubbing out one of three strokes at 250 %: the tiles it was on are wiped and what remains there painted
    /// again, in order, translucent over solid; each pixel is then what a layer made afresh without it has, nothing
    /// of it left, and the tile far from it is not touched (nor sent to the GPU again).
    #[test]
    fn a_wiped_and_repainted_layer_is_one_made_without_what_was_rubbed_out() {
        let (a, b, c) = (square(10.0, 10.0, 60.0), square(40.0, 40.0, 60.0), square(900.0, 900.0, 20.0));
        let mut layer = Layer::with_scale(2.5);
        layer.fill(&a, [30, 30, 30], 255);
        layer.fill(&b, [255, 224, 102], 128);
        layer.fill(&c, [30, 30, 30], 255);
        for tile in layer.tiles.values_mut() {
            tile.dirty = false;
        }
        let far = ((900.0 * 2.5) as i32 / TILE, (900.0 * 2.5) as i32 / TILE);
        let wiped = layer.tiles_meeting(&[[10.0, 10.0, 70.0, 70.0]]);
        layer.wipe(&wiped);
        assert!(!wiped.is_empty() && !wiped.contains(&far));
        assert!(!layer.tiles[&far].dirty, "untouched");
        assert!(wiped.iter().all(|k| !layer.tiles.contains_key(k)), "taken off until painted again");
        let reach = layer.area_of_tiles(&wiped).unwrap();
        for shape in [&b, &c] {
            let (l, t) = (shape[0][0], shape[0][1]);
            if l < reach[2] && t < reach[3] {
                layer.fill_on(shape, if shape == &b { [255, 224, 102] } else { [30, 30, 30] }, if shape == &b { 128 } else { 255 }, &wiped);
            }
        }
        let mut fresh = Layer::with_scale(2.5);
        fresh.fill(&b, [255, 224, 102], 128);
        fresh.fill(&c, [30, 30, 30], 255);
        assert_eq!(layer.pixels(), fresh.pixels());
        assert_eq!(layer.tile_count(), fresh.tile_count(), "no empty tile kept");
    }

    /// Rubbing out all there was on a tile lets the tile go, its texture with it, rather than keeping it empty.
    #[test]
    fn a_tile_rubbed_clean_is_let_go() {
        let mut layer = Layer::with_scale(2.5);
        let (lone, other) = (square(10.0, 10.0, 20.0), square(600.0, 10.0, 20.0));
        layer.fill(&lone, [30, 30, 30], 255);
        layer.fill(&other, [30, 30, 30], 255);
        let alone = layer.tiles_meeting(&[[10.0, 10.0, 30.0, 30.0]]);
        for key in &alone {
            if let Some(tile) = layer.tiles.get_mut(key) {
                tile.image = Some(Arc::new(to_image(&tile.pixels)));
            }
        }
        let before = layer.tile_count();
        layer.wipe(&alone);
        layer.fill_on(&other, [30, 30, 30], 255, &alone);
        assert_eq!(layer.tile_count(), before - alone.len());
        assert_eq!(layer.stale.len(), 1, "its texture goes on the next paint");
        // Very many areas are taken together, and a long one finds only the tiles there are.
        let many: Vec<[f32; 4]> = (0..100).map(|i| [i as f32, 0.0, i as f32 + 1.0, 1.0]).collect();
        assert_eq!(layer.tiles_meeting(&many), layer.tiles_meeting(&[[0.0, 0.0, 100.0, 1.0]]));
        let across = layer.tiles_meeting(&[[0.0, 0.0, 1.0e6, 1.0e6]]);
        assert_eq!(across.len(), layer.tile_count());
    }

    /// Every tile in the bounding box, as the layer filled before: the reference for what must be drawn.
    fn by_bounding_box(shapes: &[Vec<Pt>], scale: f32) -> HashMap<(i32, i32), Pixmap> {
        let mut tiles: HashMap<(i32, i32), Pixmap> = HashMap::new();
        for shape in shapes {
            let mut b = PathBuilder::new();
            b.move_to(shape[0][0], shape[0][1]);
            for p in &shape[1..] {
                b.line_to(p[0], p[1]);
            }
            b.close();
            let path = b.finish().unwrap();
            let mut paint = Paint::default();
            paint.set_color_rgba8(30, 30, 30, 255);
            paint.anti_alias = true;
            let area = path.bounds();
            let tile_of = |v: f32| ((v * scale).floor() as i32).div_euclid(TILE);
            let pad = 1.0 / scale;
            for ty in tile_of(area.top() - pad)..=tile_of(area.bottom() + pad) {
                for tx in tile_of(area.left() - pad)..=tile_of(area.right() + pad) {
                    let tile = tiles.entry((tx, ty)).or_insert_with(|| Pixmap::new(TILE as u32, TILE as u32).unwrap());
                    tile.fill_path(&path, &paint, FillRule::Winding, Transform::from_row(scale, 0.0, 0.0, scale, (-tx * TILE) as f32, (-ty * TILE) as f32), None);
                }
            }
        }
        tiles
    }

    fn inked(p: &Pixmap) -> bool {
        p.data().chunks_exact(4).any(|px| px[3] != 0)
    }

    #[test]
    fn a_long_thin_stroke_makes_only_the_tiles_it_crosses() {
        let mut layer = Layer::with_scale(2.0);
        layer.fill(&[[0.0, 0.0], [3000.0, 8000.0], [3003.0, 8000.0], [3.0, 0.0]], [0, 0, 0], 255);
        let empty = layer.tiles.values().filter(|t| !inked(&t.pixels)).count();
        assert!(layer.tile_count() < 200, "{} tiles", layer.tile_count());
        // A tile the line passes within a pixel of is kept for its anti-aliased edge, which may come out blank.
        assert!(empty * 5 <= layer.tile_count(), "{empty} of {} tiles empty", layer.tile_count());
    }

    #[test]
    fn every_inked_pixel_is_drawn_as_before() {
        // Strokes in every direction, a curve, a large filled highlight and a ring with a hole.
        let ring = |cx: f32, cy: f32, r: f32| -> Vec<Pt> {
            let outer: Vec<Pt> = (0..64).map(|i| { let a = i as f32 / 64.0 * std::f32::consts::TAU; [cx + r * a.cos(), cy + r * a.sin()] }).collect();
            outer
        };
        let shapes: Vec<Vec<Pt>> = vec![
            vec![[10.0, 10.0], [1900.0, 1500.0], [1903.0, 1504.0], [12.0, 14.0]],
            vec![[2000.0, 40.0], [60.0, 1700.0], [64.0, 1703.0], [2003.0, 44.0]],
            vec![[300.0, 900.0], [1600.0, 900.0], [1600.0, 1400.0], [300.0, 1400.0]],
            (0..80).map(|i| { let t = i as f32 / 79.0; [100.0 + 1700.0 * t, 200.0 + 600.0 * (t * 6.0).sin()] }).chain((0..80).rev().map(|i| { let t = i as f32 / 79.0; [100.0 + 1700.0 * t, 204.0 + 600.0 * (t * 6.0).sin()] })).collect(),
            ring(1000.0, 600.0, 420.0),
            vec![[127.5, 127.5], [128.5, 127.5], [128.5, 128.5], [127.5, 128.5]],
        ];
        for scale in [0.5, 1.0, 2.0, 3.0] {
            let reference = by_bounding_box(&shapes, scale);
            let mut layer = Layer::with_scale(scale);
            for shape in &shapes {
                layer.fill(shape, [30, 30, 30], 255);
            }
            for (key, pixels) in reference.iter().filter(|(_, p)| inked(p)) {
                let tile = layer.tiles.get(key).unwrap_or_else(|| panic!("tile {key:?} at {scale}x is missing"));
                assert!(tile.pixels.data() == pixels.data(), "tile {key:?} at {scale}x differs");
            }
            assert!(layer.tile_count() < reference.len(), "{} tiles against {} at {scale}x", layer.tile_count(), reference.len());
        }
    }
}
