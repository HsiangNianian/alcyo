import { createContext, useContext, useEffect, useMemo, useRef, useState } from 'react'
import { sketchStarPath } from '../utils/sketch'
import { buildCharTimeline, estimateTextDurationSec, type StrokeGeom, useStrokesReady } from '../utils/strokeStore'

export type WriteMode = 'stroke' | 'wipe'

export interface DrawMotionState {
  drawScale: number
  replayTick: number
  reducedMotion: boolean
  writeMode: WriteMode
}

export const DrawMotionContext = createContext<DrawMotionState>({
  drawScale: 1,
  replayTick: 0,
  reducedMotion: false,
  writeMode: 'stroke',
})

export function useDrawMotion(): DrawMotionState {
  return useContext(DrawMotionContext)
}

function easeOutQuad(t: number): number {
  const c = Math.max(0, Math.min(1, t))
  return 1 - (1 - c) * (1 - c)
}

function buildMaskDataUri(
  strokes: StrokeGeom[],
  progresses: number[],
  isHanzi: boolean,
  settleOpacity: number,
): string {
  const sw = isHanzi ? 18 : 28
  let body = ''
  for (let i = 0; i < strokes.length; i++) {
    const p = progresses[i]
    if (p <= 0.001) continue
    const s = strokes[i]
    if (p >= 0.999) {
      body += `<path d="${s.d}" fill="none" stroke="black" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round"/>`
    } else {
      const off = (s.len * (1 - p)).toFixed(2)
      body += `<path d="${s.d}" fill="none" stroke="black" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="${s.len} ${(s.len + 2).toFixed(2)}" stroke-dashoffset="${off}"/>`
    }
  }
  if (settleOpacity > 0.01) {
    body += `<rect x="-20" y="-20" width="140" height="140" fill="black" fill-opacity="${Math.min(1, settleOpacity).toFixed(2)}"/>`
  }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-20 -20 140 140" preserveAspectRatio="none">${body}</svg>`
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`
}

function InlineHandStar({ seed, delay }: { seed: string; delay?: number }) {
  const d = useMemo(() => sketchStarPath(seed), [seed])
  return (
    <svg className="hand-star inline-hand-star" width="14" height="14" viewBox="0 0 18 18" aria-hidden="true">
      <path
        pathLength={delay != null ? 1 : undefined}
        d={d}
        fill="none"
        stroke="currentColor"
        strokeWidth={1.65}
        strokeLinecap="round"
        strokeLinejoin="round"
        className={`sketch-ink${delay != null ? ' draw-stroke' : ''}`}
        style={delay != null ? ({ '--dly': `${delay.toFixed(2)}s`, '--dur': '0.52s' } as React.CSSProperties) : undefined}
      />
    </svg>
  )
}

function renderSettledText(text: string, inlineArrows?: boolean, starDelay?: number) {
  const hasStar = text.includes('★') || text.includes('☆')
  const hasArrow = Boolean(inlineArrows && (text.includes('→') || text.includes('⇒')))
  if (!hasStar && !hasArrow) {
    return <>{text}</>
  }
  const pattern = inlineArrows ? /([→⇒★☆])/ : /([★☆])/
  const parts = text.split(pattern)
  return (
    <>
      {parts.map((p, i) => {
        if (p === '★' || p === '☆') {
          return <InlineHandStar key={i} seed={`istar-${i}-${text.length}`} delay={starDelay} />
        }
        if (inlineArrows && (p === '→' || p === '⇒')) {
          return <span key={i} className="inline-arrow">{p}</span>
        }
        return p
      })}
    </>
  )
}

function clearCharMask(el: HTMLSpanElement) {
  el.classList.remove('is-writing')
  el.style.maskImage = ''
  el.style.webkitMaskImage = ''
}

export interface HandwrittenTextProps {
  text: string
  delay?: number
  className?: string
  inlineArrows?: boolean
}

export function HandwrittenText({ text, delay = 0, className, inlineArrows }: HandwrittenTextProps) {
  const { drawScale, replayTick, reducedMotion, writeMode } = useDrawMotion()
  const strokesReady = useStrokesReady()
  const [done, setDone] = useState(drawScale === 0 || reducedMotion || !text)
  const charRefs = useRef<Array<HTMLSpanElement | null>>([])
  const chars = useMemo(() => [...text], [text])

  // Reset when text, replayTick, or writeMode changes (never on drag/vote/toggle!)
  useEffect(() => {
    if (!text || drawScale === 0 || reducedMotion) {
      setDone(true)
      return
    }
    setDone(false)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text, replayTick, writeMode])

  useEffect(() => {
    if (drawScale === 0 || reducedMotion) {
      setDone(true)
    }
  }, [drawScale, reducedMotion])

  useEffect(() => {
    if (done || writeMode !== 'stroke' || !strokesReady || drawScale === 0 || reducedMotion || chars.length === 0) return

    const timeline = buildCharTimeline(chars, drawScale)
    const startTs = performance.now() + delay * 1000 * drawScale
    const els = charRefs.current

    // Initialize hidden state before delay elapses
    for (let i = 0; i < timeline.entries.length; i++) {
      const el = els[i]
      if (!el || timeline.entries[i].isSpace) continue
      el.style.opacity = '0'
      clearCharMask(el)
    }

    const doneFlags = new Uint8Array(timeline.entries.length)
    let rafId = 0
    let cancelled = false

    const tick = (now: number) => {
      if (cancelled) return
      const elapsed = now - startTs

      if (elapsed >= timeline.totalEnd) {
        for (let i = 0; i < timeline.entries.length; i++) {
          const el = els[i]
          if (!el || timeline.entries[i].isSpace) continue
          el.style.opacity = '1'
          clearCharMask(el)
        }
        setDone(true)
        return
      }

      if (elapsed >= 0) {
        for (let i = 0; i < timeline.entries.length; i++) {
          const e = timeline.entries[i]
          if (e.isSpace || doneFlags[i]) continue
          const el = els[i]
          if (!el) continue

          if (elapsed < e.start) {
            // Not started yet (early exit since entries are chronological)
            break
          }
          if (elapsed >= e.end) {
            el.style.opacity = '1'
            clearCharMask(el)
            doneFlags[i] = 1
            continue
          }

          // Active stroke-by-stroke character
          const progresses = e.strokeSpans.map((sp) => {
            if (elapsed <= sp.start) return 0
            if (elapsed >= sp.end) return 1
            const spanDur = Math.max(1, sp.end - sp.start)
            return easeOutQuad((elapsed - sp.start) / spanDur)
          })
          const settleDur = Math.max(1, e.end - e.strokeEnd)
          const settleOpacity = elapsed <= e.strokeEnd ? 0 : easeOutQuad((elapsed - e.strokeEnd) / settleDur)
          const uri = buildMaskDataUri(e.strokes, progresses, e.isHanzi, settleOpacity)
          el.classList.add('is-writing')
          el.style.opacity = '1'
          el.style.webkitMaskImage = uri
          el.style.maskImage = uri
        }
      }

      rafId = requestAnimationFrame(tick)
    }

    rafId = requestAnimationFrame(tick)
    return () => {
      cancelled = true
      cancelAnimationFrame(rafId)
    }
    // Intentionally ignore minor delay re-calcs mid-flight so dragging/re-render never restarts animation
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [done, writeMode, strokesReady, text, replayTick, drawScale, reducedMotion])

  // Settled fast-path: ZERO svg, ZERO mask, ZERO clip-path, 100% razor-sharp native text
  if (done || drawScale === 0 || reducedMotion || !text) {
    return className ? (
      <span className={className}>{renderSettledText(text, inlineArrows)}</span>
    ) : (
      renderSettledText(text, inlineArrows)
    )
  }

  // Smooth left-to-right wipe mode (collapses cleanly to pure settled text on animationend!)
  if (writeMode === 'wipe') {
    const starDelay = +(delay + estimateTextDurationSec(text, 'wipe') + 0.08).toFixed(2)
    return (
      <span
        className={`hw-wipe ${className ?? ''}`.trim()}
        style={{ '--dly': `${delay.toFixed(2)}s`, '--dur': '0.9s' } as React.CSSProperties}
        onAnimationEnd={() => setDone(true)}
      >
        {renderSettledText(text, inlineArrows, starDelay)}
      </span>
    )
  }

  const inlineStarDelay = +(delay + estimateTextDurationSec(text, 'stroke') + 0.08).toFixed(2)
  return (
    <span className={className} data-hw-anim="1">
      {chars.map((ch, i) => {
        if (/\s/.test(ch)) {
          return ch
        }
        const isArrow = inlineArrows && (ch === '→' || ch === '⇒')
        const isStar = ch === '★' || ch === '☆'
        if (isStar) {
          return <InlineHandStar key={i} seed={`hws-${i}-${text.length}`} delay={inlineStarDelay} />
        }
        return (
          <span
            key={i}
            ref={(el) => {
              charRefs.current[i] = el
            }}
            className={`hw-ch${isArrow ? ' inline-arrow' : ''}`}
            style={{ opacity: 0 }}
          >
            {ch}
          </span>
        )
      })}
    </span>
  )
}

export interface HandwrittenSvgLabelProps {
  x: number
  y: number
  text: string
  fill: string
  delay?: number
  fontSize?: number
}

export function HandwrittenSvgLabel({
  x,
  y,
  text,
  fill,
  delay = 0,
  fontSize = 15,
}: HandwrittenSvgLabelProps) {
  const { drawScale, replayTick, reducedMotion, writeMode } = useDrawMotion()
  const strokesReady = useStrokesReady()
  const [done, setDone] = useState(drawScale === 0 || reducedMotion || !text)
  const tspanRefs = useRef<Array<SVGTSpanElement | null>>([])
  const chars = useMemo(() => [...text], [text])

  useEffect(() => {
    if (!text || drawScale === 0 || reducedMotion) {
      setDone(true)
      return
    }
    setDone(false)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text, replayTick, writeMode])

  useEffect(() => {
    if (drawScale === 0 || reducedMotion) {
      setDone(true)
    }
  }, [drawScale, reducedMotion])

  useEffect(() => {
    if (done || writeMode !== 'stroke' || !strokesReady || drawScale === 0 || reducedMotion || chars.length === 0) return

    const timeline = buildCharTimeline(chars, drawScale)
    const startTs = performance.now() + delay * 1000 * drawScale
    const els = tspanRefs.current
    for (let i = 0; i < chars.length; i++) {
      const el = els[i]
      if (el) el.setAttribute('fill-opacity', '0')
    }

    let rafId = 0
    let cancelled = false

    const tick = (now: number) => {
      if (cancelled) return
      const elapsed = now - startTs
      if (elapsed >= timeline.totalEnd) {
        for (let i = 0; i < chars.length; i++) {
          const el = els[i]
          if (el) el.removeAttribute('fill-opacity')
        }
        setDone(true)
        return
      }
      if (elapsed >= 0) {
        for (let i = 0; i < timeline.entries.length; i++) {
          const e = timeline.entries[i]
          const el = els[i]
          if (!el) continue
          if (e.isSpace) {
            el.setAttribute('fill-opacity', elapsed >= e.start ? '1' : '0')
            continue
          }
          if (elapsed < e.start) {
            el.setAttribute('fill-opacity', '0')
          } else if (elapsed >= e.end) {
            el.setAttribute('fill-opacity', '1')
          } else {
            const p = easeOutQuad((elapsed - e.start) / Math.max(1, e.end - e.start))
            el.setAttribute('fill-opacity', p.toFixed(2))
          }
        }
      }
      rafId = requestAnimationFrame(tick)
    }

    rafId = requestAnimationFrame(tick)
    return () => {
      cancelled = true
      cancelAnimationFrame(rafId)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [done, writeMode, strokesReady, text, replayTick, drawScale, reducedMotion])

  if (done || drawScale === 0 || reducedMotion || !text) {
    return (
      <text x={x} y={y} textAnchor="middle" fontSize={fontSize} fill={fill} className="edge-label-halo">
        {text}
      </text>
    )
  }

  if (writeMode === 'wipe') {
    return (
      <text
        x={x}
        y={y}
        textAnchor="middle"
        fontSize={fontSize}
        fill={fill}
        className="edge-label-halo ink-fade-in"
        style={{ '--dly': `${delay.toFixed(2)}s`, '--dur': '0.55s' } as React.CSSProperties}
        onAnimationEnd={() => setDone(true)}
      >
        {text}
      </text>
    )
  }

  return (
    <text x={x} y={y} textAnchor="middle" fontSize={fontSize} fill={fill} className="edge-label-halo">
      {chars.map((ch, i) => (
        <tspan
          key={i}
          ref={(el) => {
            tspanRefs.current[i] = el
          }}
          fillOpacity={0}
        >
          {ch}
        </tspan>
      ))}
    </text>
  )
}
