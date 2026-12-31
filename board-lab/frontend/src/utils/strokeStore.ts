import { useEffect, useState } from 'react'

export interface StrokeGeom {
  /** SVG path string in 0..100 coordinates */
  d: string
  /** Exact Euclidean polyline length in 0..100 units (min 2 so dots animate cleanly) */
  len: number
}

export interface CharStrokeData {
  strokes: StrokeGeom[]
  isHanzi: boolean
}

export interface StrokeSpan {
  start: number
  end: number
}

export interface CharTimelineEntry {
  char: string
  isSpace: boolean
  isHanzi: boolean
  strokes: StrokeGeom[]
  start: number
  end: number
  strokeEnd: number
  strokeSpans: StrokeSpan[]
}

export interface TextTimeline {
  entries: CharTimelineEntry[]
  totalEnd: number
}

type RawStrokePack = Record<string, Array<Array<[number, number]>>>

let latinPack: RawStrokePack | null = null
let hanziPack: RawStrokePack | null = null
let loadPromise: Promise<void> | null = null
let readyFlag = false
const listeners = new Set<() => void>()
const geomCache = new Map<string, CharStrokeData>()

const FALLBACK_STROKE_PTS: Array<Array<[number, number]>> = [
  [[12, 18], [88, 18]],
  [[12, 55], [88, 82]],
]

function compileStrokes(rawStrokes: Array<Array<[number, number]>>, isHanzi: boolean): CharStrokeData {
  const strokes: StrokeGeom[] = []
  for (const pts of rawStrokes) {
    if (!pts || pts.length === 0) continue
    if (pts.length === 1) {
      const [x, y] = pts[0]
      strokes.push({ d: `M${x} ${y}L${x} ${y + 0.5}`, len: 2 })
      continue
    }
    let d = `M${pts[0][0]} ${pts[0][1]}`
    let len = 0
    for (let i = 1; i < pts.length; i++) {
      const [px, py] = pts[i - 1]
      const [cx, cy] = pts[i]
      d += `L${cx} ${cy}`
      len += Math.hypot(cx - px, cy - py)
    }
    strokes.push({ d, len: Math.max(2, +len.toFixed(2)) })
  }
  return { strokes, isHanzi }
}

async function fetchHanziPack(): Promise<RawStrokePack> {
  const res = await fetch('/strokes/hanzi.json.gz')
  if (!res.ok) throw new Error(`hanzi.json.gz ${res.status}`)
  const buf = await res.arrayBuffer()
  const bytes = new Uint8Array(buf)
  if (bytes.length >= 2 && bytes[0] === 0x1f && bytes[1] === 0x8b) {
    const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))
    return (await new Response(stream).json()) as RawStrokePack
  }
  return JSON.parse(new TextDecoder().decode(bytes)) as RawStrokePack
}

async function fetchLatinPack(): Promise<RawStrokePack> {
  const res = await fetch('/strokes/latin.json')
  if (!res.ok) throw new Error(`latin.json ${res.status}`)
  return (await res.json()) as RawStrokePack
}

export function loadStrokePacks(): Promise<void> {
  if (readyFlag) return Promise.resolve()
  if (loadPromise) return loadPromise
  loadPromise = Promise.all([
    fetchLatinPack().catch((err) => {
      console.warn('[strokeStore] latin pack failed:', err)
      return {} as RawStrokePack
    }),
    fetchHanziPack().catch((err) => {
      console.warn('[strokeStore] hanzi pack failed:', err)
      return {} as RawStrokePack
    }),
  ]).then(([latin, hanzi]) => {
    latinPack = latin
    hanziPack = hanzi
    geomCache.clear()
    readyFlag = true
    for (const cb of listeners) cb()
  })
  return loadPromise
}

export function areStrokesReady(): boolean {
  return readyFlag
}

export function useStrokesReady(): boolean {
  const [ready, setReady] = useState(readyFlag)
  useEffect(() => {
    if (readyFlag) {
      setReady(true)
      return
    }
    const onReady = () => setReady(true)
    listeners.add(onReady)
    loadStrokePacks()
    return () => {
      listeners.delete(onReady)
    }
  }, [])
  return ready
}

export function getCharStrokes(ch: string): CharStrokeData {
  if (!ch || /\s/.test(ch)) {
    return { strokes: [], isHanzi: false }
  }
  const cached = geomCache.get(ch)
  if (cached) return cached

  let data: CharStrokeData
  if (hanziPack && hanziPack[ch]) {
    data = compileStrokes(hanziPack[ch], true)
  } else if (latinPack && latinPack[ch]) {
    data = compileStrokes(latinPack[ch], false)
  } else {
    data = compileStrokes(FALLBACK_STROKE_PTS, false)
  }
  if (readyFlag) {
    geomCache.set(ch, data)
  }
  return data
}

function clampNum(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v))
}

/**
 * Computes per-character & per-stroke reveal timeline in milliseconds, scaled by drawScale.
 */
export function buildCharTimeline(chars: string[], drawScale: number): TextTimeline {
  const rawEntries: Array<{
    char: string
    isSpace: boolean
    isHanzi: boolean
    strokes: StrokeGeom[]
    rawStart: number
    rawEnd: number
    rawStrokeEnd: number
    rawStrokeSpans: StrokeSpan[]
  }> = []

  let cursor = 0
  let nonSpaceCount = 0
  const gap = 16

  for (const ch of chars) {
    if (/\s/.test(ch)) {
      rawEntries.push({
        char: ch,
        isSpace: true,
        isHanzi: false,
        strokes: [],
        rawStart: cursor,
        rawEnd: cursor,
        rawStrokeEnd: cursor,
        rawStrokeSpans: [],
      })
      cursor += 14
      continue
    }
    nonSpaceCount += 1
    const { strokes, isHanzi } = getCharStrokes(ch)
    const count = Math.max(1, strokes.length)
    const charDur = isHanzi
      ? clampNum(count * 46, 170, 460)
      : clampNum(count * 48, 72, 165)
    const start = cursor
    const end = start + charDur
    const strokeWindow = charDur * 0.9
    const strokeEnd = start + strokeWindow

    // Allocate stroke time proportionally to stroke length (with a floor so short strokes stay visible)
    const weights = strokes.map((s) => Math.max(18, s.len))
    const totalW = weights.reduce((a, b) => a + b, 0) || 1
    const strokeSpans: StrokeSpan[] = []
    let sCur = start
    for (let i = 0; i < strokes.length; i++) {
      const sDur = (weights[i] / totalW) * strokeWindow
      strokeSpans.push({ start: sCur, end: sCur + sDur })
      sCur += sDur
    }

    rawEntries.push({
      char: ch,
      isSpace: false,
      isHanzi,
      strokes,
      rawStart: start,
      rawEnd: end,
      rawStrokeEnd: strokeEnd,
      rawStrokeSpans: strokeSpans,
    })
    cursor = end + gap
  }

  const rawTotal = rawEntries.length > 0 ? Math.max(...rawEntries.map((e) => e.rawEnd)) : 0
  // Smoothly compress very long strings (> 22 non-space chars) toward max 3200ms at 1x
  const compress = nonSpaceCount > 22 && rawTotal > 3200 ? 3200 / rawTotal : 1
  const scale = compress * drawScale

  const entries: CharTimelineEntry[] = rawEntries.map((e) => ({
    char: e.char,
    isSpace: e.isSpace,
    isHanzi: e.isHanzi,
    strokes: e.strokes,
    start: e.rawStart * scale,
    end: e.rawEnd * scale,
    strokeEnd: e.rawStrokeEnd * scale,
    strokeSpans: e.rawStrokeSpans.map((sp) => ({
      start: sp.start * scale,
      end: sp.end * scale,
    })),
  }))

  return {
    entries,
    totalEnd: rawTotal * scale,
  }
}

/**
 * Estimate how many seconds (at 1x drawScale) a text string takes to finish writing,
 * so marks (circles, highlights, underlines, strikes) and stars draw right after text finishes.
 */
export function estimateTextDurationSec(text: string, writeMode: 'stroke' | 'wipe' = 'stroke'): number {
  if (!text) return 0
  if (writeMode === 'wipe') return 0.78
  const chars = [...text]
  if (readyFlag) {
    return +(buildCharTimeline(chars, 1).totalEnd / 1000).toFixed(2)
  }
  let raw = 0
  let nonSpace = 0
  for (const ch of chars) {
    if (/\s/.test(ch)) {
      raw += 0.014
      continue
    }
    nonSpace += 1
    if (/[\u4e00-\u9fff]/.test(ch)) raw += 0.25
    else raw += 0.095
    raw += 0.016
  }
  if (nonSpace > 22 && raw > 3.2) return 3.2
  return +raw.toFixed(2)
}
