/** Deterministic human-drawn whiteboard marker SVG paths (zero deps, zero jitter). */

export interface Box {
  x: number
  y: number
  w: number
  h: number
}

export function hashSeed(str: string): number {
  let h = 2166136261
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i)
    h = Math.imul(h, 16777619)
  }
  return h >>> 0
}

function makeRng(seed: string | number) {
  let s = typeof seed === 'number' ? seed >>> 0 : hashSeed(seed)
  if (s === 0) s = 0x9e3779b9
  return () => {
    s ^= s << 13
    s ^= s >>> 17
    s ^= s << 5
    return ((s >>> 0) / 0xffffffff) * 2 - 1 // [-1, 1]
  }
}

/** Authentic hand-drawn marker oval/loop with overlapping tail (circling a word or metric!). */
export function sketchCircleLoopPath(w: number, h: number, seed: string): string {
  const rng = makeRng(seed)
  const cx = w / 2
  const cy = h / 2
  const rx = Math.max(14, w / 2 - 3)
  const ry = Math.max(10, h / 2 - 3)
  const steps = 20
  const startAngle = -0.35 + rng() * 0.25
  const totalSweep = Math.PI * 2 + 0.42 // unmistakable marker overshoot tail!
  const pts: Array<[number, number]> = []
  for (let i = 0; i <= steps; i++) {
    const t = i / steps
    const a = startAngle + t * totalSweep
    const spiral = 1 + (t - 0.5) * 0.075 + rng() * 0.06
    pts.push([cx + Math.cos(a) * rx * spiral, cy + Math.sin(a) * ry * spiral])
  }
  const d: string[] = [`M ${pts[0][0].toFixed(1)} ${pts[0][1].toFixed(1)}`]
  for (let i = 1; i < pts.length - 1; i++) {
    const p = pts[i]
    const n = pts[i + 1]
    d.push(`Q ${p[0].toFixed(1)} ${p[1].toFixed(1)} ${((p[0] + n[0]) / 2).toFixed(1)} ${((p[1] + n[1]) / 2).toFixed(1)}`)
  }
  const last = pts[pts.length - 1]
  d.push(`L ${last[0].toFixed(1)} ${last[1].toFixed(1)}`)
  return d.join(' ')
}

/** Bold wavy hand-drawn marker underline + shorter second emphasis stroke. */
export function sketchDoubleUnderlinePath(w: number, seed: string): string {
  const rng = makeRng(seed)
  const j = (s = 1.6) => +(rng() * s).toFixed(1)
  const p1 = `M 2 ${(4.2 + j(1.3)).toFixed(1)} Q ${(w * 0.28).toFixed(1)} ${(1.1 + j(1.8)).toFixed(1)} ${(w * 0.54).toFixed(1)} ${(4.1 + j(1.4)).toFixed(1)} T ${(w - 2).toFixed(1)} ${(4.6 + j(1.5)).toFixed(1)}`
  const p2 = `M ${(w * 0.06).toFixed(1)} ${(7.9 + j(0.9)).toFixed(1)} Q ${(w * 0.5).toFixed(1)} ${(5.6 + j(1.3)).toFixed(1)} ${(w * 0.89).toFixed(1)} ${(7.4 + j(0.9)).toFixed(1)}`
  return `${p1} ${p2}`
}

/** Single wavy marker underline for phrases, branch labels, and owners. */
export function sketchUnderlinePath(w: number, seed: string): string {
  const rng = makeRng(seed)
  const j = (s = 1.5) => +(rng() * s).toFixed(1)
  return `M 1 ${(4.7 + j(1.1)).toFixed(1)} Q ${(w * 0.34).toFixed(1)} ${(1.6 + j(1.7)).toFixed(1)} ${(w * 0.55).toFixed(1)} ${(4.5 + j(1.1)).toFixed(1)} T ${(w - 1).toFixed(1)} ${(4.8 + j(1.3)).toFixed(1)}`
}

/** Organic rough-edged chisel-tip highlighter polygon (slanted ends, gentle wavy edges). */
export function sketchBrushHighlightPath(w: number, h: number, seed: string): string {
  const rng = makeRng(seed)
  const j = (s = 1.6) => +(rng() * s).toFixed(1)
  const yTop = Math.max(2, h * 0.14)
  const yBot = Math.max(yTop + 8, h * 0.9)
  return [
    `M ${(4 + j()).toFixed(1)} ${(yTop + j()).toFixed(1)}`,
    `Q ${(w * 0.35).toFixed(1)} ${(yTop - 1.5 + j()).toFixed(1)} ${(w * 0.68).toFixed(1)} ${(yTop + 1.2 + j()).toFixed(1)}`,
    `T ${(w - 2 + j()).toFixed(1)} ${(yTop + j()).toFixed(1)}`,
    `L ${(w - 6 + j()).toFixed(1)} ${(yBot + j()).toFixed(1)}`,
    `Q ${(w * 0.62).toFixed(1)} ${(yBot + 1.4 + j()).toFixed(1)} ${(w * 0.32).toFixed(1)} ${(yBot - 1 + j()).toFixed(1)}`,
    `T ${(1 + j()).toFixed(1)} ${(yBot + j()).toFixed(1)}`,
    'Z',
  ].join(' ')
}

/** Expressive two-stroke hand-drawn cross-out slash (unmistakably crossed out, even on multi-line text!). */
export function sketchStrikePath(w: number, h: number, seed: string): string {
  const rng = makeRng(seed)
  const yL = h * (0.62 + rng() * 0.08)
  const yR = h * (0.38 - rng() * 0.08)
  const s1 = `M -2 ${yL.toFixed(1)} Q ${(w * 0.48).toFixed(1)} ${(h * 0.48 + rng() * 2.6).toFixed(1)} ${(w + 3).toFixed(1)} ${yR.toFixed(1)}`
  const s2 = `M 1 ${(h * 0.44 + rng() * 2).toFixed(1)} Q ${(w * 0.52).toFixed(1)} ${(h * 0.52 + rng() * 2).toFixed(1)} ${(w + 1).toFixed(1)} ${(h * 0.46 + rng() * 2).toFixed(1)}`
  return `${s1} ${s2}`
}

/** True hand-drawn curly brace `{` or `}` to group open notes without drawing a box! */
export function sketchCurlyBracePath(h: number, side: 'left' | 'right', seed: string): string {
  const rng = makeRng(seed)
  const j = () => +(rng() * 1.2).toFixed(1)
  const mid = h / 2
  if (side === 'left') {
    return `M ${(12 + j()).toFixed(1)} 2 Q ${(5 + j()).toFixed(1)} 6 ${(6 + j()).toFixed(1)} ${(mid * 0.55).toFixed(1)} Q ${(6 + j()).toFixed(1)} ${(mid - 4).toFixed(1)} ${(1 + j()).toFixed(1)} ${mid.toFixed(1)} `
      + `Q ${(6 + j()).toFixed(1)} ${(mid + 4).toFixed(1)} ${(6 + j()).toFixed(1)} ${(mid * 1.45).toFixed(1)} Q ${(5 + j()).toFixed(1)} ${(h - 6).toFixed(1)} ${(12 + j()).toFixed(1)} ${(h - 2).toFixed(1)}`
  }
  return `M ${(2 + j()).toFixed(1)} 2 Q ${(9 + j()).toFixed(1)} 6 ${(8 + j()).toFixed(1)} ${(mid * 0.55).toFixed(1)} Q ${(8 + j()).toFixed(1)} ${(mid - 4).toFixed(1)} ${(13 + j()).toFixed(1)} ${mid.toFixed(1)} `
    + `Q ${(8 + j()).toFixed(1)} ${(mid + 4).toFixed(1)} ${(8 + j()).toFixed(1)} ${(mid * 1.45).toFixed(1)} Q ${(9 + j()).toFixed(1)} ${(h - 6).toFixed(1)} ${(2 + j()).toFixed(1)} ${(h - 2).toFixed(1)}`
}

/** 1:1 non-stretched hand-sketched box / pill / callout with authentic corner overshoot strokes! */
export function sketchHandBoxPath(
  w: number,
  h: number,
  seed: string,
  style: 'box' | 'pill' | 'callout' = 'box',
): { primary: string; secondary: string } {
  const rng = makeRng(seed)
  const j = (s = 1.6) => +(rng() * s).toFixed(1)
  if (style === 'pill') {
    // Organic rounded stadium / oval loop drawn in one continuous marker stroke with slight tail
    const rx = Math.max(18, w / 2 - 2)
    const ry = Math.max(14, h / 2 - 2)
    const cx = w / 2
    const cy = h / 2
    const ov = 3
    const primary = [
      `M ${(cx - rx * 0.78).toFixed(1)} ${(cy - ry + j(1.0)).toFixed(1)}`,
      `Q ${(cx + j(2)).toFixed(1)} ${(cy - ry - 1.4 + j(1.0)).toFixed(1)} ${(cx + rx * 0.78).toFixed(1)} ${(cy - ry + j(1.0)).toFixed(1)}`,
      `Q ${(cx + rx + 1.5 + j()).toFixed(1)} ${(cy + j(1.5)).toFixed(1)} ${(cx + rx * 0.78).toFixed(1)} ${(cy + ry + j(1.0)).toFixed(1)}`,
      `Q ${(cx + j(2)).toFixed(1)} ${(cy + ry + 1.4 + j(1.0)).toFixed(1)} ${(cx - rx * 0.78).toFixed(1)} ${(cy + ry + j(1.0)).toFixed(1)}`,
      `Q ${(cx - rx - 1.5 + j()).toFixed(1)} ${(cy + j(1.5)).toFixed(1)} ${(cx - rx * 0.78 + ov).toFixed(1)} ${(cy - ry - 0.5 + j()).toFixed(1)}`,
    ].join(' ')
    const secondary = [
      `M ${(cx - rx * 0.72).toFixed(1)} ${(cy - ry + 1 + j()).toFixed(1)}`,
      `Q ${(cx).toFixed(1)} ${(cy - ry + 0.8 + j()).toFixed(1)} ${(cx + rx * 0.72).toFixed(1)} ${(cy - ry + 1 + j()).toFixed(1)}`,
    ].join(' ')
    return { primary, secondary }
  }

  // 4 separate slightly curved marker strokes that overshoot each corner by 3-5px!
  const p = 5
  const x0 = p
  const y0 = p
  const x1 = w - p
  const y1 = h - p
  const ov = () => +(3 + (rng() * 0.5 + 0.5) * 2.5).toFixed(1)
  const build = (sc: number) =>
    [
      `M ${(x0 - ov()).toFixed(1)} ${(y0 + j(sc)).toFixed(1)} Q ${((x0 + x1) / 2 + j(2)).toFixed(1)} ${(y0 - 1.2 + j(sc)).toFixed(1)} ${(x1 + ov()).toFixed(1)} ${(y0 + j(sc)).toFixed(1)}`,
      `M ${(x1 + j(sc)).toFixed(1)} ${(y0 - ov()).toFixed(1)} Q ${(x1 + 1.4 + j(sc)).toFixed(1)} ${((y0 + y1) / 2 + j(2)).toFixed(1)} ${(x1 + j(sc)).toFixed(1)} ${(y1 + ov()).toFixed(1)}`,
      `M ${(x1 + ov()).toFixed(1)} ${(y1 + j(sc)).toFixed(1)} Q ${((x0 + x1) / 2 + j(2)).toFixed(1)} ${(y1 + 1.2 + j(sc)).toFixed(1)} ${(x0 - ov()).toFixed(1)} ${(y1 + j(sc)).toFixed(1)}`,
      `M ${(x0 + j(sc)).toFixed(1)} ${(y1 + ov()).toFixed(1)} Q ${(x0 - 1.2 + j(sc)).toFixed(1)} ${((y0 + y1) / 2 + j(2)).toFixed(1)} ${(x0 + j(sc)).toFixed(1)} ${(y0 - ov()).toFixed(1)}`,
    ].join(' ')
  return { primary: build(1.4), secondary: build(2.0) }
}

/** 1:1 non-stretched hand-sketched diamond with 4 slightly overlapping strokes. */
export function sketchHandDiamondPath(w: number, h: number, seed: string): string {
  const rng = makeRng(seed)
  const j = (s = 1.4) => +(rng() * s).toFixed(1)
  const mx = w / 2
  const my = h / 2
  const p = 5
  return [
    `M ${(mx - 2 + j()).toFixed(1)} ${(p - 2 + j()).toFixed(1)} Q ${(w * 0.78 + j()).toFixed(1)} ${(h * 0.25 + j()).toFixed(1)} ${(w - p + 3 + j()).toFixed(1)} ${(my + 1 + j()).toFixed(1)}`,
    `M ${(w - p + 2 + j()).toFixed(1)} ${(my - 2 + j()).toFixed(1)} Q ${(w * 0.76 + j()).toFixed(1)} ${(h * 0.77 + j()).toFixed(1)} ${(mx - 2 + j()).toFixed(1)} ${(h - p + 2 + j()).toFixed(1)}`,
    `M ${(mx + 2 + j()).toFixed(1)} ${(h - p + 1 + j()).toFixed(1)} Q ${(w * 0.24 + j()).toFixed(1)} ${(h * 0.75 + j()).toFixed(1)} ${(p - 3 + j()).toFixed(1)} ${(my - 1 + j()).toFixed(1)}`,
    `M ${(p - 2 + j()).toFixed(1)} ${(my + 2 + j()).toFixed(1)} Q ${(w * 0.25 + j()).toFixed(1)} ${(h * 0.24 + j()).toFixed(1)} ${(mx + 3 + j()).toFixed(1)} ${(p - 1 + j()).toFixed(1)}`,
  ].join(' ')
}

/** Legacy rect helper kept for red callouts. */
export function sketchRectPath(
  w: number,
  h: number,
  seed: string,
  _radius = 12,
  _pad = 2,
  _rough = 1.5,
): { primary: string; secondary: string } {
  return sketchHandBoxPath(w, h, seed, 'box')
}

/** Irregular organic puffy thought cloud + 2–3 trailing thought bubbles! */
export function sketchCloudPath(
  w: number,
  h: number,
  seed: string,
  pad = 10,
): { cloud: string; bubbles: Array<{ cx: number; cy: number; r: number }> } {
  const rng = makeRng(seed)
  const j = (s = 2.4) => +(rng() * s).toFixed(1)
  const x0 = pad
  const y0 = pad
  const x1 = w - pad
  const y1 = h - pad
  const iw = x1 - x0
  const ih = y1 - y0
  const pts: Array<[number, number, number]> = [] // x, y, bulge

  const addSide = (sx: number, sy: number, ex: number, ey: number, count: number, nx: number, ny: number) => {
    const weights = Array.from({ length: count }, () => 0.72 + (rng() * 0.5 + 0.5) * 0.58)
    const sum = weights.reduce((a, b) => a + b, 0)
    let acc = 0
    for (let i = 0; i < count; i++) {
      const t0 = acc / sum
      acc += weights[i]
      const t1 = acc / sum
      const ax = sx + (ex - sx) * t0
      const ay = sy + (ey - sy) * t0
      const bx = sx + (ex - sx) * t1
      const by = sy + (ey - sy) * t1
      const segLen = Math.hypot(bx - ax, by - ay)
      const bulge = Math.max(9, Math.min(20, segLen * (0.28 + (rng() * 0.5 + 0.5) * 0.14)))
      pts.push([(ax + bx) / 2 + nx * bulge + j(1.8), (ay + by) / 2 + ny * bulge + j(1.8), 1])
      pts.push([bx + j(1.5), by + j(1.5), 0])
    }
  }

  const segs: string[] = [`M ${x0.toFixed(1)} ${(y0 + 12).toFixed(1)}`]
  addSide(x0, y0 + 6, x1, y0 + 6, Math.max(3, Math.round(iw / 64)), 0, -1)
  addSide(x1, y0 + 6, x1, y1 - 6, Math.max(2, Math.round(ih / 58)), 1, 0)
  addSide(x1, y1 - 6, x0, y1 - 6, Math.max(3, Math.round(iw / 64)), 0, 1)
  addSide(x0, y1 - 6, x0, y0 + 12, Math.max(2, Math.round(ih / 58)), -1, 0)

  for (let i = 0; i + 1 < pts.length; i += 2) {
    const ctrl = pts[i]
    const end = pts[i + 1]
    segs.push(`Q ${ctrl[0].toFixed(1)} ${ctrl[1].toFixed(1)} ${end[0].toFixed(1)} ${end[1].toFixed(1)}`)
  }
  segs.push('Z')

  const bubbles = [
    { cx: x1 - 34, cy: y1 + 14, r: 6.5 },
    { cx: x1 - 18, cy: y1 + 24, r: 4.2 },
    { cx: x1 - 7, cy: y1 + 31, r: 2.6 },
  ]
  return { cloud: segs.join(' '), bubbles }
}

/** Hand-drawn diagonal marker hatching strokes for shading the top-right matrix quadrant! */
export function sketchHatchPath(x0: number, y0: number, w: number, h: number, seed: string, spacing = 13): string {
  const rng = makeRng(seed)
  const strokes: string[] = []
  for (let d = -h; d < w; d += spacing) {
    const sx = x0 + Math.max(0, d)
    const sy = y0 + Math.max(0, -d)
    const ex = x0 + Math.min(w, d + h)
    const ey = y0 + Math.min(h, w - d)
    if (Math.hypot(ex - sx, ey - sy) < 10) continue
    const j = () => +(rng() * 1.8).toFixed(1)
    strokes.push(
      `M ${(sx + j()).toFixed(1)} ${(sy + j()).toFixed(1)} Q ${((sx + ex) / 2 + j()).toFixed(1)} ${((sy + ey) / 2 + j()).toFixed(1)} ${(ex + j()).toFixed(1)} ${(ey + j()).toFixed(1)}`,
    )
  }
  return strokes.join(' ')
}

/** Double-pass organic hand-drawn T-chart lines for open `compare` blocks. */
export function sketchTChartPath(w: number, h: number, seed: string): { primary: string; secondary: string } {
  const rng = makeRng(seed)
  const j = (s = 2.0) => +(rng() * s).toFixed(1)
  const mx = w / 2
  const barY = 31
  const build = (sc: number) =>
    [
      `M ${(2 + j(sc)).toFixed(1)} ${(barY + j(sc)).toFixed(1)} Q ${(mx + j(3)).toFixed(1)} ${(barY - 2.2 + j(sc)).toFixed(1)} ${(w - 2 + j(sc)).toFixed(1)} ${(barY + j(sc)).toFixed(1)}`,
      `M ${(mx + j(sc)).toFixed(1)} ${(2 + j(sc)).toFixed(1)} Q ${(mx - 2.2 + j(2.5)).toFixed(1)} ${(h * 0.52).toFixed(1)} ${(mx + j(sc)).toFixed(1)} ${(h - 2 + j(sc)).toFixed(1)}`,
    ].join(' ')
  return { primary: build(1.4), secondary: build(2.2) }
}

/** Double-pass hand-drawn 2x2 axes with expressive open-V arrowheads. */
export function sketchCrossAxesPath(w: number, h: number, seed: string): { axes: string; secondary: string; heads: string } {
  const rng = makeRng(seed)
  const j = (s = 1.6) => +(rng() * s).toFixed(1)
  const mx = w / 2
  const my = h / 2
  const axes = [
    `M 6 ${(my + j()).toFixed(1)} Q ${(mx + j(3)).toFixed(1)} ${(my - 2.4 + j(2)).toFixed(1)} ${(w - 6).toFixed(1)} ${(my + j()).toFixed(1)}`,
    `M ${(mx + j()).toFixed(1)} ${(h - 4).toFixed(1)} Q ${(mx - 2.4 + j(2)).toFixed(1)} ${(my + j(2)).toFixed(1)} ${(mx + j()).toFixed(1)} 6`,
  ].join(' ')
  const secondary = [
    `M 10 ${(my + 1.4 + j()).toFixed(1)} Q ${(mx).toFixed(1)} ${(my + j()).toFixed(1)} ${(w - 10).toFixed(1)} ${(my + 1 + j()).toFixed(1)}`,
    `M ${(mx + 1.4 + j()).toFixed(1)} ${(h - 8).toFixed(1)} Q ${(mx).toFixed(1)} ${(my).toFixed(1)} ${(mx + 1 + j()).toFixed(1)} 10`,
  ].join(' ')
  const heads = [
    `M ${(w - 18).toFixed(1)} ${(my - 7).toFixed(1)} Q ${(w - 12).toFixed(1)} ${(my - 3).toFixed(1)} ${(w - 5).toFixed(1)} ${my.toFixed(1)} Q ${(w - 12).toFixed(1)} ${(my + 4).toFixed(1)} ${(w - 18).toFixed(1)} ${(my + 7.5).toFixed(1)}`,
    `M ${(mx - 7).toFixed(1)} 18 Q ${(mx - 3).toFixed(1)} 11 ${mx.toFixed(1)} 5 Q ${(mx + 4).toFixed(1)} 12 ${(mx + 7.5).toFixed(1)} 18`,
  ].join(' ')
  return { axes, secondary, heads }
}

/** Hand-drawn checkbox square (16x16) + bold overshooting marker checkmark! */
export function sketchCheckBoxPaths(seed: string): { box: string; check: string } {
  const rng = makeRng(seed)
  const j = (s = 0.8) => +(rng() * s).toFixed(1)
  const box = [
    `M ${(2 + j()).toFixed(1)} ${(3 + j()).toFixed(1)} L ${(14 + j()).toFixed(1)} ${(2.5 + j()).toFixed(1)}`,
    `M ${(13.5 + j()).toFixed(1)} ${(2 + j()).toFixed(1)} L ${(13.2 + j()).toFixed(1)} ${(14.5 + j()).toFixed(1)}`,
    `M ${(14.2 + j()).toFixed(1)} ${(13.6 + j()).toFixed(1)} L ${(2 + j()).toFixed(1)} ${(13.8 + j()).toFixed(1)}`,
    `M ${(2.6 + j()).toFixed(1)} ${(14.2 + j()).toFixed(1)} L ${(2.4 + j()).toFixed(1)} ${(2.2 + j()).toFixed(1)}`,
  ].join(' ')
  const check = `M ${(3.6 + j()).toFixed(1)} ${(8.4 + j()).toFixed(1)} Q ${(6.2 + j()).toFixed(1)} ${(11.2 + j()).toFixed(1)} ${(7.2 + j()).toFixed(1)} ${(12.4 + j()).toFixed(1)} Q ${(10.5 + j()).toFixed(1)} ${(7.2 + j()).toFixed(1)} ${(15.8 + j()).toFixed(1)} ${(1.2 + j()).toFixed(1)}`
  return { box, check }
}

/** Expressive hand-drawn checkmark (for Decisions). */
export function sketchCheckPath(seed: string): string {
  const rng = makeRng(seed)
  const j = () => +(rng() * 0.8).toFixed(1)
  return `M ${(2.5 + j()).toFixed(1)} ${(8.5 + j()).toFixed(1)} Q ${(5.2 + j()).toFixed(1)} ${(11.2 + j()).toFixed(1)} ${(6.5 + j()).toFixed(1)} ${(13 + j()).toFixed(1)} Q ${(9.8 + j()).toFixed(1)} ${(7 + j()).toFixed(1)} ${(15 + j()).toFixed(1)} ${(2 + j()).toFixed(1)}`
}

/** 5-stroke continuous hand-drawn marker star (18x18). */
export function sketchStarPath(seed: string): string {
  const rng = makeRng(seed)
  const j = () => +(rng() * 0.7).toFixed(1)
  return `M ${(9 + j()).toFixed(1)} ${(1.5 + j()).toFixed(1)} L ${(13.8 + j()).toFixed(1)} ${(16.2 + j()).toFixed(1)} L ${(1.8 + j()).toFixed(1)} ${(7 + j()).toFixed(1)} L ${(16.2 + j()).toFixed(1)} ${(6.6 + j()).toFixed(1)} L ${(4.2 + j()).toFixed(1)} ${(16.4 + j()).toFixed(1)} Z`
}

/** Quick two-stroke hand-drawn red X mark (12x12). */
export function sketchCrossMarkPath(seed: string): string {
  const rng = makeRng(seed)
  const j = () => +(rng() * 0.8).toFixed(1)
  return `M ${(2 + j()).toFixed(1)} ${(2 + j()).toFixed(1)} Q ${(6 + j()).toFixed(1)} ${(6 + j()).toFixed(1)} ${(10 + j()).toFixed(1)} ${(10 + j()).toFixed(1)} M ${(10 + j()).toFixed(1)} ${(2 + j()).toFixed(1)} Q ${(6 + j()).toFixed(1)} ${(6 + j()).toFixed(1)} ${(2 + j()).toFixed(1)} ${(10 + j()).toFixed(1)}`
}

/** Legacy bracket export kept for compatibility. */
export function sketchBracketPath(h: number, seed: string): string {
  return sketchCurlyBracePath(h, 'left', seed)
}

function boxAnchor(box: Box, targetX: number, targetY: number, margin = 4): [number, number] {
  const cx = box.x + box.w / 2
  const cy = box.y + box.h / 2
  const dx = targetX - cx
  const dy = targetY - cy
  const hw = box.w / 2 + margin
  const hh = box.h / 2 + margin
  if (Math.abs(dx) < 0.01 && Math.abs(dy) < 0.01) return [cx, cy]
  const tx = Math.abs(dx) > 0.01 ? hw / Math.abs(dx) : Infinity
  const ty = Math.abs(dy) > 0.01 ? hh / Math.abs(dy) : Infinity
  const t = Math.min(tx, ty)
  return [cx + dx * t, cy + dy * t]
}

export interface EdgeCurve {
  shaft: string
  head: string
  headEcho: string
  lx: number
  ly: number
  len: number
}

/** Curved hand-drawn connector arrow with tight margin & label offset OFF the shaft so arrow stays visible! */
export function computeEdgeCurve(fromBox: Box, toBox: Box, seed: string, margin = 4): EdgeCurve {
  const rng = makeRng(seed)
  const fcx = fromBox.x + fromBox.w / 2
  const fcy = fromBox.y + fromBox.h / 2
  const tcx = toBox.x + toBox.w / 2
  const tcy = toBox.y + toBox.h / 2

  const [x1, y1] = boxAnchor(fromBox, tcx, tcy, margin)
  const [x2, y2] = boxAnchor(toBox, fcx, fcy, margin)

  const dx = x2 - x1
  const dy = y2 - y1
  const rawLen = Math.hypot(dx, dy)
  const len = Math.max(1, rawLen)
  const nx = -dy / len
  const ny = dx / len
  const isWideHoriz = Math.abs(dy) < 140 && len > 420
  const bendMag = isWideHoriz ? Math.min(96, Math.max(54, len * 0.14)) : Math.max(18, Math.min(50, len * 0.16))
  const sign = isWideHoriz ? (ny < 0 ? 1 : -1) : (rng() >= 0 ? 1 : -1)
  const cx = (x1 + x2) / 2 + nx * bendMag * sign + rng() * 3
  const cy = (y1 + y2) / 2 + ny * bendMag * sign + rng() * 3

  const shaft = `M ${x1.toFixed(1)} ${y1.toFixed(1)} Q ${cx.toFixed(1)} ${cy.toFixed(1)} ${x2.toFixed(1)} ${y2.toFixed(1)}`
  const angle = Math.atan2(y2 - cy, x2 - cx)
  const ah = 11.5
  const spread = 0.45
  const head = `M ${(x2 - ah * Math.cos(angle - spread)).toFixed(1)} ${(y2 - ah * Math.sin(angle - spread)).toFixed(1)} Q ${(x2 - 4 * Math.cos(angle - 0.18)).toFixed(1)} ${(y2 - 4 * Math.sin(angle - 0.18)).toFixed(1)} ${x2.toFixed(1)} ${y2.toFixed(1)} L ${(x2 - ah * Math.cos(angle + spread)).toFixed(1)} ${(y2 - ah * Math.sin(angle + spread)).toFixed(1)}`
  const headEcho = `M ${(x2 - (ah - 2.5) * Math.cos(angle - spread - 0.1)).toFixed(1)} ${(y2 - (ah - 2.5) * Math.sin(angle - spread - 0.1)).toFixed(1)} L ${x2.toFixed(1)} ${y2.toFixed(1)}`

  // Offset label off the arrow shaft along the curve normal so the drawn arrow is NEVER occluded!
  const mx = 0.25 * x1 + 0.5 * cx + 0.25 * x2
  const my = 0.25 * y1 + 0.5 * cy + 0.25 * y2
  const isVertical = Math.abs(dy) >= Math.abs(dx)
  const off = isVertical ? 28 : 16
  const lx = mx + nx * off * (sign || 1)
  const ly = my + ny * off * (sign || 1)
  return { shaft, head, headEcho, lx, ly, len: rawLen }
}

/** Smooth curved branch arrow inside a hub-and-spoke mind-map diagram. */
export function computeLocalArrow(x1: number, y1: number, x2: number, y2: number, bend = 12): { shaft: string; head: string; len: number } {
  const dx = x2 - x1
  const dy = y2 - y1
  const rawLen = Math.hypot(dx, dy)
  const len = Math.max(1, rawLen)
  const cx = (x1 + x2) / 2 - (dy / len) * bend
  const cy = (y1 + y2) / 2 + (dx / len) * bend
  const shaft = `M ${x1.toFixed(1)} ${y1.toFixed(1)} Q ${cx.toFixed(1)} ${cy.toFixed(1)} ${x2.toFixed(1)} ${y2.toFixed(1)}`
  const angle = Math.atan2(y2 - cy, x2 - cx)
  const ah = 9
  const spread = 0.48
  const head = `M ${(x2 - ah * Math.cos(angle - spread)).toFixed(1)} ${(y2 - ah * Math.sin(angle - spread)).toFixed(1)} L ${x2.toFixed(1)} ${y2.toFixed(1)} L ${(x2 - ah * Math.cos(angle + spread)).toFixed(1)} ${(y2 - ah * Math.sin(angle + spread)).toFixed(1)}`
  return { shaft, head, len: rawLen }
}
