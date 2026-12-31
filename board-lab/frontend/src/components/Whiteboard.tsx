import {
  Highlighter,
  LayoutGrid,
  Maximize2,
  Minus,
  Pencil,
  Play,
  Plus,
  Star,
  ThumbsUp,
  Trash2,
} from 'lucide-react'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { BoardBlock, BoardColor, BoardLanguage, BoardPatchPayload, BoardState, CanvasPos, MarkKind } from '../types'
import { estimateTextDurationSec, loadStrokePacks } from '../utils/strokeStore'
import { DrawMotionContext, HandwrittenSvgLabel, HandwrittenText, useDrawMotion, type WriteMode } from './HandwrittenText'
import {
  type Box,
  computeEdgeCurve,
  computeLocalArrow,
  hashSeed,
  sketchBrushHighlightPath,
  sketchCheckBoxPaths,
  sketchCheckPath,
  sketchCircleLoopPath,
  sketchCloudPath,
  sketchCrossAxesPath,
  sketchCrossMarkPath,
  sketchCurlyBracePath,
  sketchDoubleUnderlinePath,
  sketchHandBoxPath,
  sketchHandDiamondPath,
  sketchHatchPath,
  sketchRectPath,
  sketchStarPath,
  sketchStrikePath,
  sketchTChartPath,
  sketchUnderlinePath,
} from '../utils/sketch'

interface WhiteboardProps {
  board: BoardState
  boardLanguage?: BoardLanguage
  onPatch: (patch: BoardPatchPayload) => void
}

const SPECIAL_IDS = new Set(['hmw', 'agenda', 'parking', 'decisions', 'actions'])
const MARK_CYCLE: MarkKind[] = ['', 'circle', 'underline', 'highlight', 'strike']

const LABELS = {
  zh: {
    hmw: '核心议题',
    edit: '修改',
    hmwPlaceholder: '输入核心问题…',
    hmwEmpty: 'Agent 正在分析主题… 点击可手动填写',
    agenda: '议程',
    parking: '暂存区',
    decisions: '决议',
    actions: '待办',
    tbd: '待定',
    legendMain: '主色',
    legendRed: '风险/决议',
    legendAux: '对比/待定',
    axisX: '成本 / 复杂度 →',
    axisY: '收益 / 影响 ↑',
    emptyTitle: '像真人在白板上一样画你的会议',
    emptyBody: '右侧选一套剧本播放（或点顶部「实时麦」），Agent 会实时提炼主题与核心问题，用画圈、下划线、荧光笔、流程图和曲线箭头丝滑展开。',
    qMark: '？',
    relayout: '一键智能重排（消除重叠）',
    zoomOut: '缩小',
    zoomIn: '放大',
    fit: '自动适配全部内容',
    confirm: '点击确认',
    confirmed: '已确认',
    editTitle: '点击直接修改白板标题',
    speedOff: '关',
    replayDraw: '重播手绘动画',
    strokeMode: '一笔一画',
    strokeModeTitle: '开启：文字逐笔画书写；关闭：从左到右平滑出现',
  },
  en: {
    hmw: 'Core Focus · HMW',
    edit: 'Edit',
    hmwPlaceholder: 'Type core guiding question…',
    hmwEmpty: 'Analyzing topic… click to write HMW manually',
    agenda: 'Agenda',
    parking: 'Parking Lot',
    decisions: 'Decisions',
    actions: 'Action Items',
    tbd: 'TBD',
    legendMain: 'Main',
    legendRed: 'Risk / Decision',
    legendAux: 'Compare / Open',
    axisX: 'Effort / Cost →',
    axisY: 'Impact / Value ↑',
    emptyTitle: 'Draw your meeting like a human facilitator',
    emptyBody: 'Pick a replay scenario or click Live Mic — the agent synthesizes themes, HMW, circles, underlines, diagrams, and curved arrows live.',
    qMark: '?',
    relayout: 'Auto-arrange canvas (clear overlaps)',
    zoomOut: 'Zoom out',
    zoomIn: 'Zoom in',
    fit: 'Fit all content',
    confirm: 'Click to confirm',
    confirmed: 'Confirmed',
    editTitle: 'Click to edit board title',
    speedOff: 'Off',
    replayDraw: 'Replay drawing animation',
    strokeMode: 'Strokes',
    strokeModeTitle: 'On: stroke-by-stroke writing; Off: left-to-right sweep',
  },
} as const

type DrawSpeed = 0.5 | 1 | 2 | 0
const DRAW_SPEED_KEY = 'alcyo.boardLab.drawSpeed'
const STROKE_WRITE_KEY = 'alcyo.boardLab.strokeWrite'
const SPEED_SCALE: Record<DrawSpeed, number> = { 0.5: 2, 1: 1, 2: 0.5, 0: 0 }
const animVars = (dly?: number, dur?: number): React.CSSProperties =>
  ({
    ...(dly != null ? { '--dly': `${dly.toFixed(2)}s` } : {}),
    ...(dur != null ? { '--dur': `${dur.toFixed(2)}s` } : {}),
  }) as React.CSSProperties

const afterText = (startDelay: number, text: string, writeMode: WriteMode, pad = 0.08): number =>
  +(startDelay + estimateTextDurationSec(text, writeMode) + pad).toFixed(2)

function detectBoardLang(board: BoardState, override?: BoardLanguage): 'zh' | 'en' {
  if (override === 'zh' || override === 'en') return override
  const sample = [
    board.header.title === 'Untitled Meeting' ? '' : board.header.title,
    board.header.hmw,
    ...board.agenda.map((a) => a.text),
    ...board.parking.map((p) => p.text),
    ...board.blocks.flatMap((b) => [b.title, ...b.items.map((i) => i.text)]),
    ...board.decisions.map((d) => d.text),
    ...board.actions.map((a) => a.text),
  ].join(' ')
  const cjk = (sample.match(/[\u4e00-\u9fff]/g) || []).length
  const latin = (sample.match(/[A-Za-z]/g) || []).length
  if (cjk >= 2) return 'zh'
  if (latin >= 4) return 'en'
  return 'zh'
}

const COLOR_HEX: Record<BoardColor, string> = {
  ink: '#181614',
  red: '#dc4420',
  aux: '#1f7a55',
}

const EDGE_COLOR: Record<string, string> = {
  flow: '#181614',
  cause: '#dc4420',
  vs: '#dc4420',
  support: '#1f7a55',
}

function HandCheckbox({
  checked,
  seed,
  color = '#181614',
  checkDelay,
}: {
  checked: boolean
  seed: string
  color?: string
  checkDelay?: number
}) {
  const { box, check } = useMemo(() => sketchCheckBoxPaths(seed), [seed])
  return (
    <svg className="hand-ico" width="17" height="17" viewBox="0 0 18 18" aria-hidden="true">
      <path pathLength={1} d={box} fill="none" stroke={checked ? '#5b544c' : color} strokeWidth={1.6} strokeLinecap="round" className="sketch-ink draw-stroke" />
      {checked && (
        <path pathLength={1} d={check} fill="none" stroke="#1f7a55" strokeWidth={2.2} strokeLinecap="round" strokeLinejoin="round" className="sketch-ink draw-stroke" style={animVars(checkDelay ?? 0.24, 0.5)} />
      )}
    </svg>
  )
}

function HandCheck({ checked, seed, delay }: { checked: boolean; seed: string; delay?: number }) {
  const d = useMemo(() => sketchCheckPath(seed), [seed])
  return (
    <svg className="hand-ico" width="17" height="17" viewBox="0 0 18 18" aria-hidden="true">
      <path pathLength={1} d={d} fill="none" stroke={checked ? '#1f7a55' : '#b53716'} strokeWidth={2.2} strokeLinecap="round" strokeLinejoin="round" opacity={checked ? 0.95 : 0.45} className="sketch-ink draw-stroke" style={delay != null ? animVars(delay, 0.52) : undefined} />
    </svg>
  )
}

function HandStar({ seed, color = '#dc4420', size = 15, delay }: { seed: string; color?: string; size?: number; delay?: number }) {
  const d = useMemo(() => sketchStarPath(seed), [seed])
  return (
    <svg className="hand-star" width={size} height={size} viewBox="0 0 18 18" aria-hidden="true">
      <path pathLength={1} d={d} fill="none" stroke={color} strokeWidth={1.6} strokeLinecap="round" strokeLinejoin="round" className="sketch-ink draw-stroke" style={delay != null ? animVars(delay, 0.52) : undefined} />
    </svg>
  )
}

function HandCross({ seed, color = '#dc4420', delay }: { seed: string; color?: string; delay?: number }) {
  const d = useMemo(() => sketchCrossMarkPath(seed), [seed])
  return (
    <svg className="hand-ico" width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
      <path pathLength={1} d={d} fill="none" stroke={color} strokeWidth={1.8} strokeLinecap="round" className="sketch-ink draw-stroke" style={delay != null ? animVars(delay, 0.45) : undefined} />
    </svg>
  )
}

function HandSymbol({ symbol, seed, color, delay }: { symbol?: string; seed: string; color?: string; delay?: number }) {
  const s = (symbol || '').trim()
  if (!s) return null
  if (s === '★' || s === '☆') return <HandStar seed={seed} color={color || '#dc4420'} size={14} delay={delay} />
  if (s === '✓' || s === '✔') return <HandCheck checked={true} seed={seed} delay={delay} />
  if (s === '□') return <HandCheckbox checked={false} seed={seed} color={color || '#181614'} />
  if (s === '☑') return <HandCheckbox checked={true} seed={seed} color={color || '#181614'} checkDelay={delay} />
  if (s === '✗' || s === '✕') return <HandCross seed={seed} color={color || '#dc4420'} delay={delay} />
  return <span className="bi-sym">{s} </span>
}

function computeSpecialDefaults(board: BoardState): Record<string, CanvasPos> {
  let minBX = 316
  let minBY = 140
  let maxBR = 1040
  if (board.blocks.length > 0) {
    minBX = Infinity
    minBY = Infinity
    maxBR = -Infinity
    for (const b of board.blocks) {
      const bw = b.block_type === 'flow' ? 760 : b.block_type === 'diagram' ? 492 : b.block_type === 'matrix' ? 390 : 360
      minBX = Math.min(minBX, b.x)
      minBY = Math.min(minBY, b.y)
      maxBR = Math.max(maxBR, b.x + bw)
    }
  }
  const leftX = Math.max(16, minBX - 280)
  const rightX = maxBR + 76
  const topY = Math.max(132, minBY)
  const agH = board.agenda.length ? 68 + board.agenda.length * 36 : 0
  const decH = board.decisions.length ? 76 + board.decisions.length * 52 : 0
  return {
    hmw: { x: minBX + 48, y: minBY - 116 },
    agenda: { x: leftX, y: Math.max(16, minBY - 92) },
    parking: { x: leftX, y: Math.max(16, minBY - 92) + (agH ? agH + 38 : 0) },
    decisions: { x: rightX, y: topY - 12 },
    actions: { x: rightX, y: topY + (decH ? decH + 40 : 0) },
  }
}

function MarkedSpan({
  mark,
  color,
  seed,
  markDelay = 0.48,
  children,
}: {
  mark?: MarkKind
  color: BoardColor
  seed: string
  markDelay?: number
  children: React.ReactNode
}) {
  const ref = useRef<HTMLSpanElement | null>(null)
  const [sz, setSz] = useState({ w: 96, h: 28 })

  useLayoutEffect(() => {
    if (!mark || !ref.current) return
    const update = () => {
      const nw = Math.round(ref.current?.offsetWidth || 0)
      const nh = Math.round(ref.current?.offsetHeight || 0)
      if (nw > 0 && nh > 0) setSz((p) => (p.w === nw && p.h === nh ? p : { w: nw, h: nh }))
    }
    update()
    const ro = new ResizeObserver(update)
    ro.observe(ref.current)
    return () => ro.disconnect()
  }, [mark, children])

  if (!mark) return <span className="mk-plain">{children}</span>

  const stroke = mark === 'strike' ? (color === 'ink' ? '#5b544c' : '#dc4420') : COLOR_HEX[color] || '#dc4420'
  const hlCol = color === 'red' ? 'rgba(220, 68, 32, 0.16)' : color === 'aux' ? 'rgba(31, 122, 85, 0.17)' : 'rgba(245, 196, 68, 0.36)'
  const isSingleLine = sz.h <= 34

  return (
    <span
      ref={ref}
      className={`mk-wrap mk-${mark}`}
      style={
        mark === 'highlight'
          ? ({ '--hl-col': hlCol, '--hl-dly': `${markDelay.toFixed(2)}s` } as React.CSSProperties)
          : undefined
      }
    >
      {mark === 'highlight' && isSingleLine && (
        <svg className="mk-svg mk-svg-behind" viewBox={`0 0 ${sz.w + 12} ${sz.h + 4}`} preserveAspectRatio="none" aria-hidden="true">
          <path d={sketchBrushHighlightPath(sz.w + 12, sz.h + 4, seed)} fill={hlCol} className="sketch-ink draw-brush" style={animVars(markDelay, 0.85)} />
        </svg>
      )}
      {mark === 'circle' && (
        <svg className="mk-svg mk-svg-circle" viewBox={`0 0 ${sz.w + 16} ${sz.h + 10}`} aria-hidden="true">
          <path pathLength={1} d={sketchCircleLoopPath(sz.w + 16, sz.h + 10, seed)} fill="none" stroke={stroke} strokeWidth={1.75} strokeLinecap="round" opacity={0.88} className="sketch-ink draw-stroke" style={animVars(markDelay, 0.78)} />
        </svg>
      )}
      {mark === 'underline' && (
        <svg className="mk-svg mk-svg-underline" viewBox={`0 0 ${sz.w + 4} 9`} preserveAspectRatio="none" aria-hidden="true">
          <path pathLength={1} d={sketchUnderlinePath(sz.w + 4, seed)} fill="none" stroke={stroke} strokeWidth={2} strokeLinecap="round" opacity={0.85} className="sketch-ink draw-stroke" style={animVars(markDelay, 0.68)} />
        </svg>
      )}
      {mark === 'strike' && (
        <svg className="mk-svg mk-svg-strike" viewBox={`0 0 ${sz.w + 8} ${sz.h}`} aria-hidden="true">
          <path pathLength={1} d={sketchStrikePath(sz.w + 8, sz.h, seed)} fill="none" stroke={stroke} strokeWidth={1.9} strokeLinecap="round" opacity={0.86} className="sketch-ink draw-stroke" style={animVars(markDelay, 0.62)} />
        </svg>
      )}
      <span className={`mk-text ${mark === 'highlight' && !isSingleLine ? 'mk-hl-multi mk-hl-multi-reveal' : ''}`}>{children}</span>
    </span>
  )
}

function useElementSize(ref: React.RefObject<HTMLElement | null>, depsKey: string): { w: number; h: number } {
  const [sz, setSz] = useState({ w: 260, h: 100 })
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const update = () => {
      const nw = Math.round(el.offsetWidth)
      const nh = Math.round(el.offsetHeight)
      if (nw > 0 && nh > 0) setSz((p) => (p.w === nw && p.h === nh ? p : { w: nw, h: nh }))
    }
    update()
    const ro = new ResizeObserver(update)
    ro.observe(el)
    return () => ro.disconnect()
  }, [ref, depsKey])
  return sz
}

function DiagramBlockView({
  block,
  blockDelay,
  onPatch,
}: {
  block: BoardBlock
  blockDelay: number
  onPatch: (patch: BoardPatchPayload) => void
}) {
  const { writeMode } = useDrawMotion()
  const stroke = COLOR_HEX[block.color] || '#181614'
  const items = block.items
  const W = 492
  const H = items.length <= 2 ? 226 : 288
  const cx = W / 2
  const cy = H / 2
  const hubRx = 82
  const hubRy = 35

  const spokeCoords = useMemo(() => {
    const n = items.length
    if (n === 0) return []
    const positions: Array<{ sx: number; sy: number; side: 'left' | 'right' | 'bottom' }> = []
    if (n === 1) {
      positions.push({ sx: cx, sy: H - 36, side: 'bottom' })
    } else if (n === 2) {
      positions.push({ sx: 84, sy: cy, side: 'left' })
      positions.push({ sx: W - 84, sy: cy, side: 'right' })
    } else {
      for (let i = 0; i < n; i++) {
        const left = i % 2 === 0
        const sideIdx = Math.floor(i / 2)
        const sideCount = Math.ceil((n - (left ? 0 : 1)) / 2)
        const t = sideCount <= 1 ? 0.5 : sideIdx / (sideCount - 1)
        const sy = 50 + t * (H - 100)
        positions.push({ sx: left ? 84 : W - 84, sy, side: left ? 'left' : 'right' })
      }
    }
    return positions
  }, [items.length, H, cy, cx])

  return (
    <div className="diagram-canvas" style={{ width: W, height: H }}>
      <svg className="diagram-svg" viewBox={`0 0 ${W} ${H}`} aria-hidden="true">
        {items.map((it, idx) => {
          const sp = spokeCoords[idx]
          if (!sp) return null
          const itemColor = COLOR_HEX[it.color] || stroke
          const ang = Math.atan2(sp.sy - cy, sp.sx - cx)
          const x1 = cx + Math.cos(ang) * (hubRx - 2)
          const y1 = cy + Math.sin(ang) * (hubRy - 1)
          const x2 = sp.side === 'bottom' ? sp.sx : sp.side === 'left' ? sp.sx + 68 : sp.sx - 68
          const y2 = sp.side === 'bottom' ? sp.sy - 20 : sp.sy + 4
          const arrow = computeLocalArrow(x1, y1, x2, y2, idx % 2 === 0 ? 12 : -12)
          if (arrow.len < 36) return null
          const spStart = blockDelay + 0.48 + idx * 0.45
          return (
            <g key={it.id} className="sketch-ink">
              <path pathLength={1} d={arrow.shaft} fill="none" stroke={itemColor} strokeWidth={1.85} strokeLinecap="round" opacity={0.85} className="draw-stroke" style={animVars(spStart, 0.46)} />
              <path pathLength={1} d={arrow.head} fill="none" stroke={itemColor} strokeWidth={1.85} strokeLinecap="round" strokeLinejoin="round" opacity={0.92} className="draw-stroke" style={animVars(spStart + 0.34, 0.22)} />
            </g>
          )
        })}
        <path
          pathLength={1}
          d={sketchCircleLoopPath(hubRx * 2, hubRy * 2, `${block.id}-hub`)}
          transform={`translate(${cx - hubRx}, ${cy - hubRy}) rotate(-0.8 ${hubRx} ${hubRy})`}
          fill="rgba(255, 253, 248, 0.9)"
          stroke={stroke}
          strokeWidth={2.25}
          strokeLinecap="round"
          className="sketch-ink draw-stroke"
          style={animVars(blockDelay, 0.65)}
        />
      </svg>

      <div className="diagram-hub" style={{ left: cx - hubRx + 10, top: cy - hubRy + 6, width: (hubRx - 10) * 2, height: (hubRy - 6) * 2 }}>
        <span className={`diagram-hub-text color-${block.color}`}>
          <HandwrittenText text={block.title} delay={blockDelay + 0.24} />
        </span>
      </div>

      {items.map((it, idx) => {
        const sp = spokeCoords[idx]
        if (!sp) return null
        const effMark: MarkKind = it.mark || (it.color === 'red' ? 'circle' : 'underline')
        const spStart = blockDelay + 0.48 + idx * 0.45
        const leafTextD = +(spStart + 0.54).toFixed(2)
        const leafMarkD = afterText(leafTextD, it.text, writeMode, 0.08)
        return (
          <div
            key={it.id}
            className={`diagram-leaf color-${it.color} side-${sp.side}`}
            style={{ left: sp.sx - 74, top: sp.sy - 18 }}
          >
            <MarkedSpan mark={effMark} color={it.color} seed={it.id} markDelay={leafMarkD}>
              <HandSymbol symbol={it.symbol} seed={`${it.id}-sym`} color={COLOR_HEX[it.color] || stroke} delay={leafMarkD + 0.06} />
              {it.symbol ? ' ' : null}
              <HandwrittenText text={it.text} delay={leafTextD} inlineArrows />
            </MarkedSpan>
            <span className="leaf-hover">
              <button type="button" className="icon-btn" onClick={() => onPatch({ action: 'vote_item', block_id: block.id, id: it.id, delta: 1 })} title="+1">
                <ThumbsUp size={10} />
              </button>
              <button type="button" className="icon-btn" onClick={() => onPatch({ action: 'delete_item', block_id: block.id, id: it.id })} title="Delete">
                <Trash2 size={10} />
              </button>
            </span>
          </div>
        )
      })}
    </div>
  )
}

function FlowShapeNode({
  item,
  shape,
  stroke,
  boxDelay,
  textDelay,
  symbolDelay,
  onDelete,
}: {
  item: BoardBlock['items'][number]
  shape: 'box' | 'pill' | 'diamond' | 'callout'
  stroke: string
  boxDelay: number
  textDelay: number
  symbolDelay: number
  onDelete: () => void
}) {
  const ref = useRef<HTMLDivElement | null>(null)
  const { w, h } = useElementSize(ref, `${item.id}:${item.text}:${shape}`)
  const sw = Math.max(96, w)
  const sh = Math.max(shape === 'diamond' ? 60 : 44, h)
  const nodeColor = COLOR_HEX[item.color] || stroke
  const boxPaths = useMemo(
    () => (shape === 'diamond' ? null : sketchHandBoxPath(sw, sh, item.id, shape)),
    [sw, sh, item.id, shape],
  )
  const diamondPath = useMemo(
    () => (shape === 'diamond' ? sketchHandDiamondPath(sw, sh, item.id) : ''),
    [sw, sh, item.id, shape],
  )

  return (
    <div
      ref={ref}
      className={`flow-shape shape-${shape} color-${item.color}`}
    >
      <svg className="sketch-bg" viewBox={`0 0 ${sw} ${sh}`} aria-hidden="true">
        {shape === 'diamond' ? (
          <path pathLength={1} d={diamondPath} fill="rgba(255,254,249,0.75)" stroke={nodeColor} strokeWidth={1.8} strokeLinecap="round" className="sketch-ink draw-stroke" style={animVars(boxDelay, 0.56)} />
        ) : shape === 'callout' ? (
          <path d={boxPaths!.primary} fill="rgba(220,68,32,0.055)" stroke={nodeColor} strokeWidth={1.8} strokeDasharray="6 4" strokeLinecap="round" className="sketch-ink draw-wipe" style={animVars(boxDelay, 0.6)} />
        ) : (
          <>
            <path pathLength={1} d={boxPaths!.primary} fill="none" stroke={nodeColor} strokeWidth={1.8} strokeLinecap="round" className="sketch-ink draw-stroke" style={animVars(boxDelay, 0.56)} />
            <path pathLength={1} d={boxPaths!.secondary} fill="none" stroke={nodeColor} strokeWidth={0.95} strokeLinecap="round" opacity={0.28} className="sketch-ink draw-stroke" style={animVars(boxDelay, 0.56)} />
          </>
        )}
      </svg>
      <span className="flow-shape-text">
        {shape !== 'diamond' && item.symbol && (
          <>
            <HandSymbol symbol={item.symbol} seed={`${item.id}-sym`} color={nodeColor} delay={symbolDelay} />{' '}
          </>
        )}
        <HandwrittenText text={item.text} delay={textDelay} inlineArrows />
      </span>
      <span className="flow-hover">
        <button type="button" className="icon-btn" onClick={onDelete} title="Delete">
          <Trash2 size={9} />
        </button>
      </span>
    </div>
  )
}

function FlowBlockView({
  block,
  blockDelay,
  onPatch,
}: {
  block: BoardBlock
  blockDelay: number
  onPatch: (patch: BoardPatchPayload) => void
}) {
  const { writeMode } = useDrawMotion()
  const stroke = COLOR_HEX[block.color] || '#181614'
  // Sequential Stage 1 (arrow/frame) -> Stage 2 (text) -> Stage 3 (symbol/star) timeline
  const schedule: Array<{ boxD: number; textD: number; symD: number; arrD: number }> = []
  let cursor = blockDelay + 0.3
  for (let i = 0; i < block.items.length; i++) {
    const it = block.items[i]
    const boxD = +cursor.toFixed(2)
    const textD = +(boxD + 0.18).toFixed(2)
    const textEnd = afterText(textD, it.text, writeMode, 0.06)
    const arrD = +Math.min(textEnd, boxD + 0.92).toFixed(2)
    schedule.push({ boxD, textD, symD: textEnd, arrD })
    cursor = arrD + 0.3
  }
  return (
    <div className={`flow-strip ${block.items.length <= 6 ? 'is-nowrap' : ''}`}>
      {block.items.map((it, i) => {
        const shape = (it.node_shape ||
          (it.color === 'red' || it.symbol === '!'
            ? 'callout'
            : it.symbol === '？' || it.text.includes('?') || it.text.includes('？')
              ? 'diamond'
              : i === 0 || i === block.items.length - 1
                ? 'pill'
                : 'box')) as 'box' | 'pill' | 'diamond' | 'callout'
        const sc = schedule[i]
        return (
          <div key={it.id} className="flow-node-wrap">
            <FlowShapeNode
              item={it}
              shape={shape}
              stroke={stroke}
              boxDelay={sc.boxD}
              textDelay={sc.textD}
              symbolDelay={sc.symD}
              onDelete={() => onPatch({ action: 'delete_item', block_id: block.id, id: it.id })}
            />
            {i < block.items.length - 1 && (
              <svg className="flow-link-svg" viewBox="0 0 32 22" aria-hidden="true">
                <path pathLength={1} d="M 2 12 Q 15 6.5 28 11" fill="none" stroke={stroke} strokeWidth={1.9} strokeLinecap="round" opacity={0.85} className="sketch-ink draw-stroke" style={animVars(sc.arrD, 0.34)} />
                <path pathLength={1} d="M 20.5 5.8 Q 25 8.8 29 11 Q 24.8 13.5 20.5 16.2" fill="none" stroke={stroke} strokeWidth={1.9} strokeLinecap="round" strokeLinejoin="round" opacity={0.92} className="sketch-ink draw-stroke" style={animVars(sc.arrD + 0.16, 0.2)} />
              </svg>
            )}
          </div>
        )
      })}
    </div>
  )
}

function MatrixBlockView({
  block,
  blockDelay,
  defaultAxisX,
  defaultAxisY,
}: {
  block: BoardBlock
  blockDelay: number
  defaultAxisX: string
  defaultAxisY: string
}) {
  const { writeMode } = useDrawMotion()
  const { axes, secondary, heads } = useMemo(() => sketchCrossAxesPath(364, 218, block.id), [block.id])
  const hatch = useMemo(() => sketchHatchPath(188, 18, 156, 84, `${block.id}-ht`, 13), [block.id])
  const byQ = {
    tl: block.items.filter((i) => i.quadrant === 'tl'),
    tr: block.items.filter((i) => i.quadrant === 'tr' || !i.quadrant),
    bl: block.items.filter((i) => i.quadrant === 'bl'),
    br: block.items.filter((i) => i.quadrant === 'br'),
  }
  const trHatchDelay =
    byQ.tr.length > 0
      ? Math.max(...byQ.tr.map((it, idx) => afterText(blockDelay + 0.78 + (1 + idx) * 0.45, it.text, writeMode, 0.14)))
      : blockDelay + 1.35

  const renderQuadrantItems = (items: BoardBlock['items'], defaultMark: MarkKind | undefined, qOffset: number, forceAux?: boolean) =>
    items.map((it, idx) => {
      const qTextD = +(blockDelay + 0.78 + (qOffset + idx) * 0.45).toFixed(2)
      const qMarkD = afterText(qTextD, it.text, writeMode, 0.08)
      return (
        <span key={it.id}>
          <MarkedSpan
            mark={it.mark || defaultMark}
            color={forceAux && it.color === 'ink' ? 'aux' : it.color}
            seed={it.id}
            markDelay={qMarkD}
          >
            {it.symbol && (
              <>
                <HandSymbol symbol={it.symbol} seed={`${it.id}-sym`} color={COLOR_HEX[it.color] || '#181614'} delay={qMarkD + 0.06} />{' '}
              </>
            )}
            <HandwrittenText text={it.text} delay={qTextD} inlineArrows />
          </MarkedSpan>
        </span>
      )
    })

  return (
    <div className="matrix-wrap">
      <div className="matrix-axis-y">
        <HandwrittenText text={block.y_axis || defaultAxisY} delay={blockDelay + 0.52} />
      </div>
      <div className="matrix-grid">
        <svg className="matrix-svg" viewBox="0 0 364 218" aria-hidden="true">
          <path pathLength={1} d={hatch} fill="none" stroke="#1f7a55" strokeWidth={1.4} strokeLinecap="round" opacity={0.18} className="sketch-ink draw-stroke" style={animVars(trHatchDelay, 1.1)} />
          <path pathLength={1} d={axes} fill="none" stroke="#181614" strokeWidth={1.95} strokeLinecap="round" opacity={0.86} className="sketch-ink draw-stroke" style={animVars(blockDelay, 0.55)} />
          <path pathLength={1} d={secondary} fill="none" stroke="#181614" strokeWidth={0.9} strokeLinecap="round" opacity={0.28} className="sketch-ink draw-stroke" style={animVars(blockDelay, 0.55)} />
          <path pathLength={1} d={heads} fill="none" stroke="#181614" strokeWidth={1.95} strokeLinecap="round" strokeLinejoin="round" opacity={0.92} className="sketch-ink draw-stroke" style={animVars(blockDelay + 0.38, 0.28)} />
        </svg>
        <div className="mq mq-tl">{renderQuadrantItems(byQ.tl, 'underline', 0)}</div>
        <div className="mq mq-tr">{renderQuadrantItems(byQ.tr, 'circle', 1, true)}</div>
        <div className="mq mq-bl">{renderQuadrantItems(byQ.bl, undefined, 2)}</div>
        <div className="mq mq-br">{renderQuadrantItems(byQ.br, undefined, 3)}</div>
      </div>
      <div className="matrix-axis-x">
        <HandwrittenText text={block.x_axis || defaultAxisX} delay={blockDelay + 0.52} />
      </div>
    </div>
  )
}

function CompareBlockView({ block, blockDelay }: { block: BoardBlock; blockDelay: number }) {
  const { writeMode } = useDrawMotion()
  const ref = useRef<HTMLDivElement | null>(null)
  const { w, h } = useElementSize(ref, `${block.id}:${block.rows.length}`)
  const { primary, secondary } = useMemo(() => sketchTChartPath(w, h, block.id), [w, h, block.id])

  const guessSideMark = (txt: string): MarkKind => {
    if (/风险高|放弃|排除|淘汰|卡顿|溢出|高延迟|high risk|avoid|drop/i.test(txt)) return 'strike'
    if (/实测稳|胜出|推荐|最优|低延迟|稳|winner|stable|low/i.test(txt)) return 'highlight'
    return ''
  }

  const vsRingDelay = afterText(blockDelay + 0.44, 'VS', writeMode, 0.08)

  return (
    <div ref={ref} className="cmp-open">
      <svg className="cmp-t-svg" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-hidden="true">
        <path pathLength={1} d={primary} fill="none" stroke="#1f7a55" strokeWidth={2} strokeLinecap="round" opacity={0.82} className="sketch-ink draw-stroke" style={animVars(blockDelay, 0.62)} />
        <path pathLength={1} d={secondary} fill="none" stroke="#1f7a55" strokeWidth={0.95} strokeLinecap="round" opacity={0.3} className="sketch-ink draw-stroke" style={animVars(blockDelay, 0.62)} />
      </svg>
      <div className="cmp-s-head">
        <span><HandwrittenText text={block.left_header || 'A'} delay={blockDelay + 0.34} /></span>
        <span className="cmp-vs-wrap">
          <svg className="vs-ring" viewBox="0 0 38 26" aria-hidden="true">
            <path pathLength={1} d={sketchCircleLoopPath(38, 26, `${block.id}-vs`)} fill="#fcfbf7" stroke="#dc4420" strokeWidth={1.75} className="sketch-ink draw-stroke" style={animVars(vsRingDelay, 0.62)} />
          </svg>
          <span className="cmp-vs"><HandwrittenText text="VS" delay={blockDelay + 0.44} /></span>
        </span>
        <span><HandwrittenText text={block.right_header || 'B'} delay={blockDelay + 0.34} /></span>
      </div>
      {block.rows.map((r, i) => {
        const lm = guessSideMark(r.left)
        const rm = guessSideMark(r.right)
        const lD = +(blockDelay + 0.65 + i * 0.62).toFixed(2)
        const rD = +(lD + 0.28).toFixed(2)
        const lMarkD = afterText(lD, r.left, writeMode, 0.08)
        const rMarkD = afterText(rD, r.right, writeMode, 0.08)
        return (
          <div key={i} className="cmp-s-row">
            <span className="cmp-cell">
              {lm === 'strike' && <HandCross seed={`${block.id}-lx-${i}`} delay={lMarkD + 0.06} />}
              <MarkedSpan mark={lm} color={lm === 'highlight' ? 'aux' : 'red'} seed={`${block.id}-l-${i}`} markDelay={lMarkD}>
                <HandwrittenText text={r.left} delay={lD} inlineArrows />
              </MarkedSpan>
            </span>
            <span className="cmp-cell cmp-cell-r">
              {rm === 'strike' && <HandCross seed={`${block.id}-rx-${i}`} delay={rMarkD + 0.06} />}
              <MarkedSpan mark={rm} color={rm === 'highlight' ? 'aux' : 'red'} seed={`${block.id}-r-${i}`} markDelay={rMarkD}>
                <HandwrittenText text={r.right} delay={rD} inlineArrows />
              </MarkedSpan>
            </span>
          </div>
        )
      })}
    </div>
  )
}

function SketchFrameCloud({ seed, w, h, color }: { seed: string; w: number; h: number; color: string }) {
  const sw = Math.max(80, Math.round(w))
  const sh = Math.max(64, Math.round(h))
  const { cloud, bubbles } = useMemo(() => sketchCloudPath(sw, sh, seed, 12), [sw, sh, seed])
  return (
    <svg className="sketch-bg draw-wipe" viewBox={`0 0 ${sw} ${sh}`} style={{ overflow: 'visible' }} aria-hidden="true">
      <path d={cloud} fill="rgba(244, 251, 247, 0.58)" stroke={color} strokeWidth={1.8} strokeDasharray="7 5" opacity={0.86} className="sketch-ink" />
      {bubbles.map((b, i) => (
        <circle key={i} cx={b.cx} cy={b.cy} r={b.r} fill="rgba(244, 251, 247, 0.7)" stroke={color} strokeWidth={1.4} strokeDasharray="3 2" opacity={0.78} className="sketch-ink" />
      ))}
    </svg>
  )
}

function BlockNode({
  block,
  blockDelay,
  pos,
  dragging,
  labels,
  onPointerDown,
  registerRef,
  onPatch,
}: {
  block: BoardBlock
  blockDelay: number
  pos: CanvasPos
  dragging: boolean
  labels: (typeof LABELS)['zh'] | (typeof LABELS)['en']
  onPointerDown: (e: React.PointerEvent<HTMLElement>) => void
  registerRef: (id: string, el: HTMLElement | null) => void
  onPatch: (patch: BoardPatchPayload) => void
}) {
  const { writeMode } = useDrawMotion()
  const localRef = useRef<HTMLElement | null>(null)
  const depsKey = `${block.block_type}:${block.title}:${block.items.length}:${block.rows.length}:${block.shape}`
  const { w, h } = useElementSize(localRef, depsKey)
  const stroke = COLOR_HEX[block.color] || '#181614'
  const isCloud = block.shape === 'cloud'
  const isCallout = block.shape === 'callout'
  const useBrace = block.block_type === 'cluster' && !isCloud && !isCallout && block.items.length >= 2

  const cycleMark = (itemId: string, cur?: MarkKind) => {
    const idx = MARK_CYCLE.indexOf(cur || '')
    const next = MARK_CYCLE[(idx + 1) % MARK_CYCLE.length]
    onPatch({ action: 'mark_item', block_id: block.id, id: itemId, mark: next })
  }

  return (
    <article
      ref={(el) => {
        localRef.current = el
        registerRef(block.id, el)
      }}
      data-node-id={block.id}
      className={`wb-block type-${block.block_type} ${isCloud ? 'shape-cloud' : ''} ${dragging ? 'is-dragging' : ''} color-${block.color}`}
      style={{ left: pos.x, top: pos.y }}
      onPointerDown={onPointerDown}
    >
      {isCloud && <SketchFrameCloud seed={block.id} w={w} h={h} color="#1f7a55" />}
      {isCallout && (
        <svg className="sketch-bg draw-wipe" viewBox={`0 0 ${w} ${h}`} aria-hidden="true">
          <path d={sketchRectPath(w, h, block.id, 14, 3, 1.8).primary} fill="rgba(220,68,32,0.04)" stroke="#dc4420" strokeWidth={1.8} strokeDasharray="6 4" className="sketch-ink" />
        </svg>
      )}
      {useBrace && (
        <svg className="sketch-curly-right" viewBox={`0 0 16 ${Math.max(48, h - 42)}`} preserveAspectRatio="none" aria-hidden="true">
          <path pathLength={1} d={sketchCurlyBracePath(Math.max(48, h - 42), 'right', `${block.id}-br`)} fill="none" stroke={stroke} strokeWidth={1.8} strokeLinecap="round" opacity={0.62} className="sketch-ink draw-stroke" style={animVars(blockDelay + 0.6, 0.9)} />
        </svg>
      )}

      <div className="blk-inner">
        {block.block_type !== 'diagram' && (
          <>
            <div className="blk-head">
              <h2 className="blk-title">
                <HandwrittenText text={block.title} delay={blockDelay} />
              </h2>
              <button
                type="button"
                className="icon-btn blk-del"
                onClick={() => onPatch({ action: 'delete_block', id: block.id })}
                aria-label="Delete"
              >
                <Trash2 size={12} />
              </button>
            </div>
            <svg className="blk-underline" viewBox="0 0 220 11" preserveAspectRatio="none" aria-hidden="true">
              <path pathLength={1} d={sketchDoubleUnderlinePath(220, block.id)} fill="none" stroke={stroke} strokeWidth={1.95} strokeLinecap="round" opacity={0.82} className="sketch-ink draw-stroke" style={animVars(afterText(blockDelay, block.title, writeMode, 0.05), 0.65)} />
            </svg>
          </>
        )}

        {block.block_type === 'diagram' && (
          <>
            <button
              type="button"
              className="icon-btn blk-del diagram-del"
              onClick={() => onPatch({ action: 'delete_block', id: block.id })}
              aria-label="Delete"
            >
              <Trash2 size={12} />
            </button>
            <DiagramBlockView block={block} blockDelay={blockDelay} onPatch={onPatch} />
          </>
        )}

        {block.block_type === 'cluster' && (
          <ul className="blk-items">
            {block.items.map((it, idx) => {
              const autoMark: MarkKind =
                it.mark ||
                (it.starred ? 'highlight' : it.color === 'red' ? (it.text.length <= 14 ? 'circle' : 'underline') : '')
              const itemD = +(blockDelay + 0.42 + idx * 0.52).toFixed(2)
              const markD = afterText(itemD, it.text, writeMode, 0.08)
              return (
                <li key={it.id} className={`blk-item color-${it.color}`}>
                  <span className="bi-bullet">
                    {autoMark === 'strike' ? (
                      <HandCross seed={it.id} delay={markD + 0.06} />
                    ) : it.symbol ? (
                      <HandSymbol symbol={it.symbol} seed={`${it.id}-sym`} color={COLOR_HEX[it.color] || stroke} delay={markD + 0.06} />
                    ) : (
                      '·'
                    )}
                  </span>
                  <span className="bi-text">
                    <MarkedSpan mark={autoMark} color={it.color} seed={it.id} markDelay={markD}>
                      <HandwrittenText text={it.text} delay={itemD} inlineArrows />
                    </MarkedSpan>
                  </span>
                  {it.votes > 0 && <span className="bi-votes">+{it.votes}</span>}
                  <span className="bi-hover">
                    <button type="button" className="icon-btn" onClick={() => cycleMark(it.id, autoMark)} title="Mark">
                      <Highlighter size={10} />
                    </button>
                    <button type="button" className="icon-btn" onClick={() => onPatch({ action: 'vote_item', block_id: block.id, id: it.id, delta: 1 })} title="+1">
                      <ThumbsUp size={10} />
                    </button>
                    <button type="button" className="icon-btn" onClick={() => onPatch({ action: 'star_item', block_id: block.id, id: it.id })} title="Star">
                      <Star size={10} fill={it.starred ? '#dc4420' : 'none'} color={it.starred ? '#dc4420' : 'currentColor'} />
                    </button>
                    <button type="button" className="icon-btn" onClick={() => onPatch({ action: 'delete_item', block_id: block.id, id: it.id })} title="Delete">
                      <Trash2 size={10} />
                    </button>
                  </span>
                </li>
              )
            })}
          </ul>
        )}

        {block.block_type === 'compare' && <CompareBlockView block={block} blockDelay={blockDelay} />}
        {block.block_type === 'flow' && <FlowBlockView block={block} blockDelay={blockDelay} onPatch={onPatch} />}
        {block.block_type === 'matrix' && <MatrixBlockView block={block} blockDelay={blockDelay} defaultAxisX={labels.axisX} defaultAxisY={labels.axisY} />}
      </div>
    </article>
  )
}

export default function Whiteboard({ board, boardLanguage, onPatch }: WhiteboardProps) {
  const lang = useMemo(() => detectBoardLang(board, boardLanguage), [board, boardLanguage])
  const L = LABELS[lang]

  const canvasRef = useRef<HTMLElement | null>(null)
  const nodeRefs = useRef<Record<string, HTMLElement | null>>({})
  const [zoom, setZoom] = useState(1)
  const zoomRef = useRef(zoom)
  zoomRef.current = zoom
  const [drawSpeed, setDrawSpeed] = useState<DrawSpeed>(() => {
    try {
      const saved = localStorage.getItem(DRAW_SPEED_KEY)
      if (saved === '0.5' || saved === '1' || saved === '2' || saved === '0') return Number(saved) as DrawSpeed
    } catch {
      // ignore storage errors
    }
    return 1
  })
  const [strokeWrite, setStrokeWrite] = useState<boolean>(() => {
    try {
      const saved = localStorage.getItem(STROKE_WRITE_KEY)
      if (saved === '0' || saved === 'false') return false
    } catch {
      // ignore storage errors
    }
    return true
  })
  const [replayTick, setReplayTick] = useState(0)
  const [reducedMotion, setReducedMotion] = useState(false)
  useEffect(() => {
    try {
      localStorage.setItem(STROKE_WRITE_KEY, strokeWrite ? '1' : '0')
    } catch {
      // ignore
    }
  }, [strokeWrite])
  useEffect(() => {
    loadStrokePacks()
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)')
    setReducedMotion(mq.matches)
    const onChange = (e: MediaQueryListEvent) => setReducedMotion(e.matches)
    mq.addEventListener('change', onChange)
    return () => mq.removeEventListener('change', onChange)
  }, [])
  useEffect(() => {
    try {
      localStorage.setItem(DRAW_SPEED_KEY, String(drawSpeed))
    } catch {
      // ignore
    }
  }, [drawSpeed])
  const [pan, setPan] = useState({ x: 0, y: 0 })
  const [panning, setPanning] = useState(false)
  const [draggingId, setDraggingId] = useState<string | null>(null)
  const [localPos, setLocalPos] = useState<Record<string, CanvasPos>>({})
  const [boxes, setBoxes] = useState<Record<string, Box>>({})

  const dragRef = useRef<{
    id: string
    startX: number
    startY: number
    origX: number
    origY: number
    curX: number
    curY: number
    moved: boolean
  } | null>(null)
  const panRef = useRef<{ startX: number; startY: number; origX: number; origY: number } | null>(null)

  const [editingTitle, setEditingTitle] = useState(false)
  const [titleDraft, setTitleDraft] = useState(board.header.title)
  const [editingHmw, setEditingHmw] = useState(false)
  const [hmwDraft, setHmwDraft] = useState(board.header.hmw)
  const justDraggedRef = useRef(false)

  useEffect(() => { setTitleDraft(board.header.title) }, [board.header.title])
  useEffect(() => { setHmwDraft(board.header.hmw) }, [board.header.hmw])

  const defaults = useMemo(() => computeSpecialDefaults(board), [board])

  const posOf = useCallback(
    (id: string): CanvasPos => {
      if (localPos[id]) return localPos[id]
      const blk = board.blocks.find((b) => b.id === id)
      if (blk) return { x: blk.x, y: blk.y }
      return board.layout?.[id] ?? defaults[id] ?? { x: 40, y: 40 }
    },
    [localPos, board.blocks, board.layout, defaults],
  )

  const registerRef = useCallback((id: string, el: HTMLElement | null) => {
    nodeRefs.current[id] = el
  }, [])

  const measureBoxes = useCallback(() => {
    const next: Record<string, Box> = {}
    const ids = new Set<string>([...board.blocks.map((b) => b.id), ...SPECIAL_IDS])
    for (const id of ids) {
      const el = nodeRefs.current[id]
      if (!el) continue
      const p = posOf(id)
      next[id] = { x: p.x, y: p.y, w: el.offsetWidth || 240, h: el.offsetHeight || 80 }
    }
    setBoxes(next)
  }, [board.blocks, posOf])

  useLayoutEffect(() => {
    const raf = requestAnimationFrame(measureBoxes)
    return () => cancelAnimationFrame(raf)
  }, [measureBoxes, board])

  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      if (dragRef.current) {
        const d = dragRef.current
        const dx = e.clientX - d.startX
        const dy = e.clientY - d.startY
        if (!d.moved && Math.hypot(dx, dy) > 4) {
          d.moved = true
          setDraggingId(d.id)
        }
        if (d.moved) {
          const z = zoomRef.current || 1
          const nx = Math.round(d.origX + dx / z)
          const ny = Math.round(d.origY + dy / z)
          d.curX = nx
          d.curY = ny
          setLocalPos((prev) => ({ ...prev, [d.id]: { x: nx, y: ny } }))
          setBoxes((prev) => (prev[d.id] ? { ...prev, [d.id]: { ...prev[d.id], x: nx, y: ny } } : prev))
        }
        return
      }
      if (panRef.current) {
        const p = panRef.current
        setPan({ x: p.origX + (e.clientX - p.startX), y: p.origY + (e.clientY - p.startY) })
      }
    }

    const onUp = () => {
      if (dragRef.current) {
        const d = dragRef.current
        dragRef.current = null
        setDraggingId(null)
        if (d.moved) {
          justDraggedRef.current = true
          setTimeout(() => { justDraggedRef.current = false }, 80)
          onPatch({ action: 'move_node', id: d.id, x: d.curX, y: d.curY })
          setLocalPos((prev) => {
            const next = { ...prev }
            delete next[d.id]
            return next
          })
        }
      }
      if (panRef.current) {
        panRef.current = null
        setPanning(false)
      }
    }

    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onUp)
    return () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    }
  }, [onPatch])

  const startNodeDrag = (e: React.PointerEvent<HTMLElement>, id: string) => {
    if (e.button !== 0) return
    if ((e.target as HTMLElement).closest('button, input, textarea')) return
    e.stopPropagation()
    const pos = posOf(id)
    dragRef.current = {
      id,
      startX: e.clientX,
      startY: e.clientY,
      origX: pos.x,
      origY: pos.y,
      curX: pos.x,
      curY: pos.y,
      moved: false,
    }
  }

  const startCanvasPan = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    if ((e.target as HTMLElement).closest('.wb-block, .canvas-island, .center-tools, button, input')) return
    setPanning(true)
    panRef.current = { startX: e.clientX, startY: e.clientY, origX: pan.x, origY: pan.y }
  }

  const fitView = useCallback(() => {
    const el = canvasRef.current
    if (!el) return
    const visibleIds: string[] = [...board.blocks.map((b) => b.id)]
    if (board.header.hmw || board.blocks.length > 0) visibleIds.push('hmw')
    if (board.agenda.length > 0) visibleIds.push('agenda')
    if (board.parking.length > 0) visibleIds.push('parking')
    if (board.decisions.length > 0) visibleIds.push('decisions')
    if (board.actions.length > 0) visibleIds.push('actions')
    if (visibleIds.length === 0) {
      setZoom(1)
      setPan({ x: 0, y: 0 })
      return
    }
    let minX = Infinity
    let minY = Infinity
    let maxX = -Infinity
    let maxY = -Infinity
    for (const id of visibleIds) {
      const p = posOf(id)
      const dom = nodeRefs.current[id]
      const w = dom?.offsetWidth || (id === 'hmw' ? 520 : 300)
      const h = dom?.offsetHeight || (id === 'hmw' ? 84 : 160)
      minX = Math.min(minX, p.x)
      minY = Math.min(minY, p.y)
      maxX = Math.max(maxX, p.x + w)
      maxY = Math.max(maxY, p.y + h)
    }
    const contentW = Math.max(360, maxX - minX + 76)
    const contentH = Math.max(240, maxY - minY + 76)
    const vw = el.clientWidth
    const vh = el.clientHeight
    const nextZ = Math.max(0.46, Math.min(1.06, +Math.min((vw - 24) / contentW, (vh - 24) / contentH).toFixed(2)))
    setZoom(nextZ)
    setPan({
      x: Math.round((vw - (maxX - minX) * nextZ) / 2 - minX * nextZ),
      y: Math.round((vh - (maxY - minY) * nextZ) / 2 - minY * nextZ),
    })
  }, [board, posOf])

  useEffect(() => {
    const t = setTimeout(() => {
      measureBoxes()
      fitView()
    }, 90)
    return () => clearTimeout(t)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [board.blocks.length, board.decisions.length, board.agenda.length, board.parking.length, Boolean(board.header.hmw)])

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault()
      setZoom((z) => Math.max(0.45, Math.min(1.85, +(z - e.deltaY * 0.001).toFixed(2))))
    }
  }

  const commitTitle = () => {
    setEditingTitle(false)
    const next = titleDraft.trim()
    if (next && next !== board.header.title) {
      onPatch({ action: 'edit_header', title: next })
    } else {
      setTitleDraft(board.header.title)
    }
  }

  const commitHmw = () => {
    setEditingHmw(false)
    const next = hmwDraft.trim()
    if (next !== board.header.hmw) {
      onPatch({ action: 'edit_header', hmw: next })
    }
  }

  const showHmw = Boolean(board.header.hmw) || board.blocks.length > 0
  const isEmpty =
    board.blocks.length === 0 &&
    board.agenda.length === 0 &&
    board.parking.length === 0 &&
    board.decisions.length === 0 &&
    board.actions.length === 0 &&
    !board.header.hmw

  const parkRef = useRef<HTMLElement | null>(null)
  const parkSz = useElementSize(parkRef, `${board.parking.length}`)
  const actRef = useRef<HTMLElement | null>(null)
  const actSz = useElementSize(actRef, `${board.actions.length}`)
  const writeMode: WriteMode = strokeWrite ? 'stroke' : 'wipe'

  // Stage 1 (Arrows) -> Stage 2 (Text) -> Stage 3 (Circles, Highlights, Underlines, Strikes, Stars)
  const incomingArrowEnd = useMemo(() => {
    const map = new Map<string, number>()
    let renderedIdx = 0
    for (const e of board.edges) {
      const fb = boxes[e.from_id]
      const tb = boxes[e.to_id]
      if (!fb || !tb) continue
      const curve = computeEdgeCurve(fb, tb, e.id)
      if (!e.label?.trim() && curve.len < 48) continue
      const edgeStart = 0.14 + renderedIdx * 0.22
      const arrowLand = Math.min(2.2, edgeStart + 0.74)
      map.set(e.to_id, Math.max(map.get(e.to_id) ?? 0, arrowLand))
      renderedIdx += 1
    }
    return map
  }, [board.edges, boxes])

  const hmwStr = board.header.hmw || L.hmwEmpty
  const hmwBadgeStarDelay = afterText(0.15, L.hmw, writeMode, 0.05)
  const hmwMarkDelay = afterText(0.34, hmwStr, writeMode, 0.08)
  const hmwUlDelay = afterText(0.34, hmwStr, writeMode, 0.22)
  const agendaUlDelay = afterText(0.26, L.agenda, writeMode, 0.05)
  const decStarDelay = afterText(0.85, L.decisions, writeMode, 0.06)
  const decUlDelay = afterText(0.85, L.decisions, writeMode, 0.14)

  return (
    <main className="board-wrap">
      <svg width="0" height="0" style={{ position: 'absolute', pointerEvents: 'none' }} aria-hidden="true">
        <defs>
          <filter id="marker-ink" x="-10%" y="-10%" width="120%" height="120%">
            <feTurbulence type="fractalNoise" baseFrequency="0.045" numOctaves="2" seed="7" result="noise" />
            <feDisplacementMap in="SourceGraphic" in2="noise" scale="1.2" xChannelSelector="R" yChannelSelector="G" />
          </filter>
        </defs>
      </svg>

      <DrawMotionContext.Provider value={{ drawScale: SPEED_SCALE[drawSpeed], replayTick, reducedMotion, writeMode: strokeWrite ? 'stroke' : 'wipe' }}>
      <div
        className={`board-sheet ${drawSpeed === 0 ? 'no-draw-anim' : ''}`}
        id="whiteboard-export-root"
        style={{ '--draw-scale': SPEED_SCALE[drawSpeed] } as React.CSSProperties}
      >
        <header className="zone-top">
          <div className="zt-main">
            {editingTitle ? (
              <input
                className="zt-title-input"
                autoFocus
                value={titleDraft}
                onChange={(e) => setTitleDraft(e.target.value)}
                onBlur={commitTitle}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') commitTitle()
                  if (e.key === 'Escape') {
                    setTitleDraft(board.header.title)
                    setEditingTitle(false)
                  }
                }}
              />
            ) : (
              <h1 className="zt-title" onClick={() => setEditingTitle(true)} title={L.editTitle}>
                <HandwrittenText text={board.header.title} delay={0.05} />
                <Pencil size={13} className="title-edit-ico" />
              </h1>
            )}
          </div>
          <div className="zt-meta">
            <span className="zt-date">{board.header.date}</span>
            <div className="color-legend" aria-label={L.legendMain}>
              <span><i className="cl-dot" style={{ background: '#181614' }} />{L.legendMain}</span>
              <span><i className="cl-dot" style={{ background: '#dc4420' }} />{L.legendRed}</span>
              <span><i className="cl-dot" style={{ background: '#1f7a55' }} />{L.legendAux}</span>
            </div>
          </div>
        </header>

        <section
          ref={canvasRef}
          className={`zone-canvas ${panning ? 'is-panning' : ''}`}
          onPointerDown={startCanvasPan}
          onWheel={handleWheel}
        >
          {isEmpty && (
            <div className="canvas-empty">
              <h3>{L.emptyTitle}</h3>
              <p>{L.emptyBody}</p>
            </div>
          )}

          <div
            key={replayTick}
            className="canvas-stage"
            style={{ transform: `translate(${Math.round(pan.x)}px, ${Math.round(pan.y)}px) scale(${zoom})` }}
          >
            <svg className="edges-svg" aria-hidden="true">
              {(() => {
                let renderedIdx = 0
                return board.edges.map((e) => {
                  const fb = boxes[e.from_id]
                  const tb = boxes[e.to_id]
                  if (!fb || !tb) return null
                  const curve = computeEdgeCurve(fb, tb, e.id)
                  if (!e.label?.trim() && curve.len < 48) return null
                  const { shaft, head, headEcho, lx, ly } = curve
                  const stroke = EDGE_COLOR[e.kind] || '#181614'
                  const dashed = e.kind === 'vs' || e.kind === 'support'
                  const edgeStart = 0.14 + renderedIdx * 0.22
                  renderedIdx += 1
                  return (
                    <g key={e.id}>
                      <path
                        pathLength={dashed ? undefined : 1}
                        d={shaft}
                        fill="none"
                        stroke={stroke}
                        strokeWidth={2.05}
                        strokeDasharray={dashed ? '7 4.5' : undefined}
                        strokeLinecap="round"
                        opacity={0.82}
                        className={`sketch-ink ${dashed ? 'draw-wipe' : 'draw-stroke-slow'}`}
                        style={animVars(edgeStart, 0.68)}
                      />
                      <path
                        pathLength={1}
                        d={head}
                        fill="none"
                        stroke={stroke}
                        strokeWidth={2.05}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        opacity={0.92}
                        className="sketch-ink draw-stroke"
                        style={animVars(edgeStart + 0.52, 0.26)}
                      />
                      <path
                        pathLength={1}
                        d={headEcho}
                        fill="none"
                        stroke={stroke}
                        strokeWidth={1}
                        strokeLinecap="round"
                        opacity={0.38}
                        className="sketch-ink draw-stroke"
                        style={animVars(edgeStart + 0.56, 0.24)}
                      />
                      {e.label && (
                        <HandwrittenSvgLabel
                          x={lx}
                          y={ly + 4}
                          text={e.label}
                          fill={stroke}
                          delay={edgeStart + 0.72}
                        />
                      )}
                    </g>
                  )
                })
              })()}
            </svg>

            {showHmw && (
              <section
                ref={(el) => registerRef('hmw', el)}
                data-node-id="hmw"
                className={`canvas-island island-hmw ${draggingId === 'hmw' ? 'is-dragging' : ''}`}
                style={{ left: posOf('hmw').x, top: posOf('hmw').y }}
                onPointerDown={(e) => startNodeDrag(e, 'hmw')}
              >
                <div className="hmw-badge">
                  <span className="hmw-badge-title">
                    <HandStar seed="hmw-star" color="#dc4420" size={14} delay={hmwBadgeStarDelay} />
                    <HandwrittenText text={L.hmw} delay={0.15} />
                  </span>
                  <button
                    type="button"
                    className="hmw-edit-btn"
                    onClick={() => setEditingHmw(true)}
                    title={L.edit}
                  >
                    <Pencil size={10} />
                    <span>{L.edit}</span>
                  </button>
                </div>
                {editingHmw ? (
                  <input
                    className="hmw-input"
                    autoFocus
                    placeholder={L.hmwPlaceholder}
                    value={hmwDraft}
                    onChange={(e) => setHmwDraft(e.target.value)}
                    onBlur={commitHmw}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') commitHmw()
                      if (e.key === 'Escape') {
                        setHmwDraft(board.header.hmw)
                        setEditingHmw(false)
                      }
                    }}
                  />
                ) : (
                  <p
                    className={`hmw-text ${board.header.hmw ? '' : 'is-placeholder'}`}
                    onClick={() => { if (!justDraggedRef.current) setEditingHmw(true) }}
                    title={L.edit}
                  >
                    <MarkedSpan mark={board.header.hmw ? 'highlight' : ''} color="red" seed="hmw-hl" markDelay={hmwMarkDelay}>
                      <HandwrittenText text={hmwStr} delay={0.34} />
                    </MarkedSpan>
                  </p>
                )}
                <svg className="hmw-underline" viewBox="0 0 420 11" preserveAspectRatio="none" aria-hidden="true">
                  <path pathLength={1} d={sketchDoubleUnderlinePath(420, 'hmw-ul')} fill="none" stroke="#dc4420" strokeWidth={2.05} strokeLinecap="round" opacity={0.82} className="sketch-ink draw-stroke" style={animVars(hmwUlDelay, 0.72)} />
                </svg>
              </section>
            )}

            {board.agenda.length > 0 && (
              <section
                ref={(el) => registerRef('agenda', el)}
                data-node-id="agenda"
                className={`canvas-island island-agenda ${draggingId === 'agenda' ? 'is-dragging' : ''}`}
                style={{ left: posOf('agenda').x, top: posOf('agenda').y }}
                onPointerDown={(e) => startNodeDrag(e, 'agenda')}
              >
                <div className="open-h">
                  <HandwrittenText text={L.agenda} delay={0.26} />
                  <span className="open-count">{board.agenda.filter((a) => a.done).length}/{board.agenda.length}</span>
                </div>
                <svg className="blk-underline" viewBox="0 0 180 9" preserveAspectRatio="none" aria-hidden="true">
                  <path pathLength={1} d={sketchUnderlinePath(180, 'agenda-ul')} fill="none" stroke="#181614" strokeWidth={1.85} strokeLinecap="round" opacity={0.75} className="sketch-ink draw-stroke" style={animVars(agendaUlDelay, 0.62)} />
                </svg>
                <ul className="wb-list">
                  {board.agenda.map((a, idx) => {
                    const rowD = +(0.48 + idx * 0.52).toFixed(2)
                    const rowMarkD = afterText(rowD, a.text, writeMode, 0.08)
                    return (
                      <li key={a.id} className={`wb-row ${a.done ? 'is-done' : ''}`}>
                        <button
                          type="button"
                          className="item-chk"
                          onClick={() => onPatch({ action: 'toggle_agenda', id: a.id })}
                          aria-label={L.agenda}
                        >
                          <HandCheckbox checked={a.done} seed={a.id} checkDelay={rowMarkD + 0.04} />
                        </button>
                        <span className="wb-row-text">
                          {a.done ? (
                            <MarkedSpan mark="strike" color="ink" seed={`${a.id}-done`} markDelay={rowMarkD}>
                              <HandwrittenText text={a.text} delay={rowD} inlineArrows />
                            </MarkedSpan>
                          ) : (
                            <HandwrittenText text={a.text} delay={rowD} inlineArrows />
                          )}
                        </span>
                        <button type="button" className="icon-btn row-del" onClick={() => onPatch({ action: 'delete_agenda', id: a.id })}>
                          <Trash2 size={11} />
                        </button>
                      </li>
                    )
                  })}
                </ul>
              </section>
            )}

            {board.parking.length > 0 && (
              <section
                ref={(el) => {
                  parkRef.current = el
                  registerRef('parking', el)
                }}
                data-node-id="parking"
                className={`canvas-island island-parking ${draggingId === 'parking' ? 'is-dragging' : ''}`}
                style={{ left: posOf('parking').x, top: posOf('parking').y }}
                onPointerDown={(e) => startNodeDrag(e, 'parking')}
              >
                <SketchFrameCloud seed="parking" w={parkSz.w} h={parkSz.h} color="#1f7a55" />
                <div className="island-inner">
                  <div className="open-h is-aux">
                    <HandwrittenText text={`${L.qMark} ${L.parking}`} delay={0.62} />
                    <span className="open-count">{board.parking.length}</span>
                  </div>
                  <ul className="wb-list">
                    {board.parking.map((p, idx) => (
                      <li key={p.id} className="wb-row is-aux">
                        <span className="wb-sym">{L.qMark}</span>
                        <span className="wb-row-text">
                          <HandwrittenText text={p.text} delay={0.85 + idx * 0.52} inlineArrows />
                        </span>
                        <button type="button" className="icon-btn row-del" onClick={() => onPatch({ action: 'delete_parking', id: p.id })}>
                          <Trash2 size={11} />
                        </button>
                      </li>
                    ))}
                  </ul>
                </div>
              </section>
            )}

            {board.blocks.map((b, bIdx) => {
              const blockDelay = +Math.max(0.32 + bIdx * 0.38, (incomingArrowEnd.get(b.id) ?? 0) + 0.06).toFixed(2)
              return (
                <BlockNode
                  key={b.id}
                  block={b}
                  blockDelay={blockDelay}
                  pos={posOf(b.id)}
                  dragging={draggingId === b.id}
                  labels={L}
                  onPointerDown={(e) => startNodeDrag(e, b.id)}
                  registerRef={registerRef}
                  onPatch={onPatch}
                />
              )
            })}

            {board.decisions.length > 0 && (
              <section
                ref={(el) => registerRef('decisions', el)}
                data-node-id="decisions"
                className={`canvas-island island-decisions ${draggingId === 'decisions' ? 'is-dragging' : ''}`}
                style={{ left: posOf('decisions').x, top: posOf('decisions').y }}
                onPointerDown={(e) => startNodeDrag(e, 'decisions')}
              >
                <div className="open-h is-red">
                  <span className="open-h-title">
                    <HandStar seed="dec-star" color="#dc4420" size={16} delay={decStarDelay} />
                    <HandwrittenText text={L.decisions} delay={0.85} />
                  </span>
                  <span className="open-count">{board.decisions.length}</span>
                </div>
                <svg className="blk-underline" viewBox="0 0 200 11" preserveAspectRatio="none" aria-hidden="true">
                  <path pathLength={1} d={sketchDoubleUnderlinePath(200, 'decisions-ul')} fill="none" stroke="#dc4420" strokeWidth={2} strokeLinecap="round" opacity={0.82} className="sketch-ink draw-stroke" style={animVars(decUlDelay, 0.65)} />
                </svg>
                <ul className="wb-list">
                  {board.decisions.map((d, idx) => {
                    const dD = +(1.08 + idx * 0.65).toFixed(2)
                    const dMarkD = afterText(dD, d.text, writeMode, 0.08)
                    return (
                      <li key={d.id} className={`wb-row is-decision ${d.confirmed ? 'is-confirmed' : ''}`}>
                        <button
                          type="button"
                          className="item-chk"
                          onClick={() => onPatch({ action: 'confirm_decision', id: d.id })}
                          title={d.confirmed ? L.confirmed : L.confirm}
                        >
                          <HandCheck checked={d.confirmed} seed={d.id} delay={dMarkD + 0.08} />
                        </button>
                        <span className="wb-row-text">
                          <MarkedSpan mark="highlight" color={d.confirmed ? 'aux' : 'red'} seed={d.id} markDelay={dMarkD}>
                            <HandwrittenText text={d.text} delay={dD} inlineArrows />
                          </MarkedSpan>
                        </span>
                        <button type="button" className="icon-btn row-del" onClick={() => onPatch({ action: 'delete_decision', id: d.id })}>
                          <Trash2 size={11} />
                        </button>
                      </li>
                    )
                  })}
                </ul>
              </section>
            )}

            {board.actions.length > 0 && (
              <section
                ref={(el) => {
                  actRef.current = el
                  registerRef('actions', el)
                }}
                data-node-id="actions"
                className={`canvas-island island-actions ${draggingId === 'actions' ? 'is-dragging' : ''}`}
                style={{ left: posOf('actions').x, top: posOf('actions').y }}
                onPointerDown={(e) => startNodeDrag(e, 'actions')}
              >
                <svg className="sketch-bracket" viewBox={`0 0 14 ${Math.max(52, actSz.h)}`} preserveAspectRatio="none" aria-hidden="true">
                  <path pathLength={1} d={sketchCurlyBracePath(Math.max(52, actSz.h), 'left', 'actions-br')} fill="none" stroke="#1f7a55" strokeWidth={2} strokeLinecap="round" opacity={0.82} className="sketch-ink draw-stroke" style={animVars(1.02, 0.85)} />
                </svg>
                <div className="island-inner">
                  <div className="open-h">
                    <span className="open-h-title">
                      <HandCheckbox checked={false} seed="act-hdr" color="#181614" />
                      <HandwrittenText text={L.actions} delay={1.12} />
                    </span>
                    <span className="open-count">{board.actions.length}</span>
                  </div>
                  <ul className="wb-list">
                    {board.actions.map((a, idx) => {
                      const aD = +(1.32 + idx * 0.75).toFixed(2)
                      const aMarkD = afterText(aD, a.text, writeMode, 0.08)
                      const ownerStr = `@${a.owner ? a.owner.replace(/^@+/, '') : L.tbd}`
                      const owD = afterText(aD, a.text, writeMode, 0.06)
                      const owMarkD = afterText(owD, ownerStr, writeMode, 0.06)
                      const ddlD = afterText(owD, ownerStr, writeMode, 0.06)
                      const ddlMarkD = a.deadline ? afterText(ddlD, a.deadline, writeMode, 0.08) : ddlD
                      return (
                        <li key={a.id} className={`wb-action ${a.done ? 'is-done' : ''}`}>
                          <div className="wb-action-top">
                            <button
                              type="button"
                              className="item-chk"
                              onClick={() => onPatch({ action: 'toggle_action', id: a.id })}
                              aria-label={L.actions}
                            >
                              <HandCheckbox checked={a.done} seed={a.id} checkDelay={aMarkD + 0.04} />
                            </button>
                            <span className="wb-row-text">
                              {a.done ? (
                                <MarkedSpan mark="strike" color="ink" seed={`${a.id}-done`} markDelay={aMarkD}>
                                  <HandwrittenText text={a.text} delay={aD} inlineArrows />
                                </MarkedSpan>
                              ) : (
                                <HandwrittenText text={a.text} delay={aD} inlineArrows />
                              )}
                            </span>
                            <button type="button" className="icon-btn row-del" onClick={() => onPatch({ action: 'delete_action', id: a.id })}>
                              <Trash2 size={11} />
                            </button>
                          </div>
                          <div className="wb-action-meta">
                            <span className={a.owner ? 'meta-owner' : 'meta-miss'}>
                              <MarkedSpan mark="underline" color="aux" seed={`${a.id}-ow`} markDelay={owMarkD}>
                                <HandwrittenText text={ownerStr} delay={owD} />
                              </MarkedSpan>
                            </span>
                            {a.deadline && (
                              <span className="meta-ddl">
                                <MarkedSpan mark="circle" color="red" seed={`${a.id}-ddl`} markDelay={ddlMarkD}>
                                  <HandwrittenText text={a.deadline} delay={ddlD} />
                                </MarkedSpan>
                              </span>
                            )}
                          </div>
                        </li>
                      )
                    })}
                  </ul>
                </div>
              </section>
            )}
          </div>

          <div className="center-tools">
            <div className="speed-group" role="group" aria-label={L.replayDraw}>
              {([0.5, 1, 2, 0] as DrawSpeed[]).map((spd) => (
                <button
                  key={spd}
                  type="button"
                  className={`speed-btn ${drawSpeed === spd ? 'is-active' : ''}`}
                  onClick={() => {
                    setDrawSpeed(spd)
                    if (spd !== 0) setReplayTick((t) => t + 1)
                  }}
                >
                  {spd === 0 ? L.speedOff : `${spd}×`}
                </button>
              ))}
            </div>
            <button
              type="button"
              className={`stroke-toggle-btn ${strokeWrite ? 'is-active' : ''}`}
              aria-pressed={strokeWrite}
              onClick={() => {
                setStrokeWrite((prev) => !prev)
                if (drawSpeed !== 0) setReplayTick((t) => t + 1)
              }}
              title={L.strokeModeTitle}
            >
              {L.strokeMode}
            </button>
            <button
              type="button"
              className="icon-btn"
              onClick={() => {
                if (drawSpeed === 0) setDrawSpeed(1)
                setReplayTick((t) => t + 1)
              }}
              title={L.replayDraw}
            >
              <Play size={12} />
            </button>
            <span className="tools-sep" aria-hidden="true" />
            <button type="button" className="icon-btn" onClick={() => onPatch({ action: 'relayout' })} title={L.relayout}>
              <LayoutGrid size={13} />
            </button>
            <button type="button" className="icon-btn" onClick={() => setZoom((z) => Math.max(0.45, +(z - 0.1).toFixed(2)))} aria-label={L.zoomOut}>
              <Minus size={14} />
            </button>
            <span className="zoom-val">{Math.round(zoom * 100)}%</span>
            <button type="button" className="icon-btn" onClick={() => setZoom((z) => Math.min(1.85, +(z + 0.1).toFixed(2)))} aria-label={L.zoomIn}>
              <Plus size={14} />
            </button>
            <button type="button" className="icon-btn" onClick={fitView} title={L.fit}>
              <Maximize2 size={13} />
            </button>
          </div>
        </section>
      </div>
      </DrawMotionContext.Provider>
    </main>
  )
}
