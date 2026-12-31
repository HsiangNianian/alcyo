import { toSvg } from 'html-to-image'

let cachedFontCss: string | null = null

async function blobToDataUrl(url: string): Promise<string> {
  const res = await fetch(url)
  if (!res.ok) throw new Error(`Failed to fetch font ${url}: ${res.status}`)
  const buf = await res.arrayBuffer()
  const bytes = new Uint8Array(buf)
  let bin = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return `data:font/ttf;base64,${btoa(bin)}`
}

async function buildEmbeddedFontCss(): Promise<string> {
  if (cachedFontCss) return cachedFontCss
  const [caveat, changan] = await Promise.all([
    blobToDataUrl('/fonts/caveat.ttf'),
    blobToDataUrl('/fonts/pingfang-changan.ttf'),
  ])
  // Explicit single-weight 400..700 descriptor (matches styles.css) & explicit font/ttf MIME
  cachedFontCss = [
    `@font-face { font-family: "Alcyo Caveat"; src: url("${caveat}") format("truetype"); font-weight: 400 700; font-style: normal; unicode-range: U+0020-024F, U+0400-04FF; }`,
    `@font-face { font-family: "Alcyo Changan"; src: url("${changan}") format("truetype"); font-weight: 400 700; font-style: normal; }`,
  ].join('\n')
  return cachedFontCss
}

/**
 * Exports the actual hand-drawn DOM + SVG whiteboard at 2x resolution with exact Alcyo handwriting fonts.
 * Uses a warmup draw pass on the decoded SVG image so Chromium fully rasterizes the 4.1MB embedded CJK font.
 */
export async function exportWhiteboardPng(sheetEl: HTMLElement, filename: string): Promise<string> {
  const nodes = [...sheetEl.querySelectorAll<HTMLElement>('[data-node-id]')]
  let minX = 0
  let minY = 0
  let maxX = 1280
  let maxY = 720
  if (nodes.length > 0) {
    minX = Infinity
    minY = Infinity
    maxX = -Infinity
    maxY = -Infinity
    for (const el of nodes) {
      const x = el.offsetLeft
      const y = el.offsetTop
      const w = el.offsetWidth
      const h = el.offsetHeight
      minX = Math.min(minX, x)
      minY = Math.min(minY, y)
      maxX = Math.max(maxX, x + w)
      maxY = Math.max(maxY, y + h)
    }
  }
  const margin = 56
  const headerEl = sheetEl.querySelector<HTMLElement>('.zone-top')
  const headerH = headerEl ? headerEl.offsetHeight : 64
  const contentW = Math.max(780, Math.ceil(maxX - minX + margin * 2))
  const contentH = Math.max(460, Math.ceil(maxY - minY + margin * 2))
  const totalH = headerH + contentH

  const wrapper = document.createElement('div')
  wrapper.style.position = 'fixed'
  wrapper.style.left = '-12000px'
  wrapper.style.top = '0'
  wrapper.style.pointerEvents = 'none'
  wrapper.style.zIndex = '-1'

  const clone = sheetEl.cloneNode(true) as HTMLElement
  clone.classList.add('is-exporting')
  clone.classList.remove('no-draw-anim')
  clone.style.width = `${contentW}px`
  clone.style.height = `${totalH}px`
  clone.style.borderRadius = '0'
  clone.style.border = 'none'
  clone.style.boxShadow = 'none'
  clone.style.background = '#fcfbf7'
  clone.style.fontFamily = "'Alcyo Caveat', 'Alcyo Changan', sans-serif"

  const cloneCanvas = clone.querySelector<HTMLElement>('.zone-canvas')
  if (cloneCanvas) {
    cloneCanvas.style.width = `${contentW}px`
    cloneCanvas.style.height = `${contentH}px`
  }
  const cloneStage = clone.querySelector<HTMLElement>('.canvas-stage')
  if (cloneStage) {
    cloneStage.style.transform = `translate(${Math.round(margin - minX)}px, ${Math.round(margin - minY)}px) scale(1)`
  }
  // Strip entrance animations and force settled visibility
  clone.querySelectorAll<SVGGeometryElement>('.draw-stroke, .draw-stroke-slow').forEach((el) => {
    el.classList.remove('draw-stroke', 'draw-stroke-slow', 'draw-delay-mark')
    el.style.strokeDasharray = 'none'
    el.style.strokeDashoffset = '0'
    el.style.animation = 'none'
    el.style.opacity = '1'
  })
  clone.querySelectorAll<HTMLElement | SVGElement>('.ink-write, .draw-wipe, .hw-wipe, .draw-brush, .ink-fade-in').forEach((el) => {
    el.classList.remove('ink-write', 'draw-wipe', 'hw-wipe', 'draw-brush', 'ink-fade-in')
    el.style.clipPath = 'none'
    el.style.opacity = '1'
    el.style.animation = 'none'
    el.style.removeProperty('animation-delay')
    el.style.removeProperty('animation-duration')
    if (el.tagName.toLowerCase() === 'path') {
      el.style.transform = 'scaleX(1)'
    }
  })
  clone.querySelectorAll<HTMLElement>('.hw-ch').forEach((el) => {
    el.classList.remove('is-writing')
    el.style.opacity = '1'
    el.style.maskImage = 'none'
    el.style.webkitMaskImage = 'none'
  })
  // Collapse any mid-animation stroke-by-stroke wrappers into plain crisp text nodes
  // (preserving inline hand-drawn SVGs like InlineHandStar and .inline-arrow spans!)
  clone.querySelectorAll<HTMLElement>('[data-hw-anim]').forEach((wrap) => {
    const frag = document.createDocumentFragment()
    wrap.childNodes.forEach((child) => {
      if (child instanceof HTMLElement && child.classList.contains('hw-ch')) {
        if (child.classList.contains('inline-arrow')) {
          const arrow = document.createElement('span')
          arrow.className = 'inline-arrow'
          arrow.textContent = child.textContent || ''
          frag.appendChild(arrow)
        } else {
          frag.appendChild(document.createTextNode(child.textContent || ''))
        }
      } else {
        frag.appendChild(child.cloneNode(true))
      }
    })
    wrap.replaceWith(frag)
  })
  clone.querySelectorAll<HTMLElement>('.mk-hl-multi-reveal').forEach((el) => {
    el.classList.remove('mk-hl-multi-reveal')
    el.style.backgroundSize = '100% 100%'
    el.style.animation = 'none'
  })
  clone.querySelectorAll<SVGTSpanElement>('tspan[fill-opacity]').forEach((el) => {
    el.removeAttribute('fill-opacity')
  })

  wrapper.appendChild(clone)
  document.body.appendChild(wrapper)

  try {
    await document.fonts.ready
    const fontEmbedCSS = await buildEmbeddedFontCss()
    const svgDataUrl = await toSvg(clone, {
      backgroundColor: '#fcfbf7',
      fontEmbedCSS,
      skipAutoScale: true,
      cacheBust: false,
      filter: (node) => {
        if (node instanceof HTMLElement) {
          if (node.classList.contains('center-tools')) return false
          if (node.classList.contains('hmw-edit-btn')) return false
          if (node.classList.contains('title-edit-ico')) return false
        }
        return true
      },
    })

    // Decode & warm up 2 draws so Chromium's SVG foreignObject finishes painting the 4.1MB embedded CJK font
    const img = new Image()
    img.src = svgDataUrl
    await img.decode()

    const pixelRatio = 2
    const canvas = document.createElement('canvas')
    canvas.width = contentW * pixelRatio
    canvas.height = totalH * pixelRatio
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('Canvas 2D context unavailable')
    ctx.scale(pixelRatio, pixelRatio)
    ctx.fillStyle = '#fcfbf7'
    ctx.fillRect(0, 0, contentW, totalH)
    ctx.drawImage(img, 0, 0, contentW, totalH)
    await new Promise((r) => setTimeout(r, 140))
    ctx.fillStyle = '#fcfbf7'
    ctx.fillRect(0, 0, contentW, totalH)
    ctx.drawImage(img, 0, 0, contentW, totalH)

    const dataUrl = canvas.toDataURL('image/png')
    const safeName = filename.replace(/[\\/:*?"<>|]/g, '_').trim() || 'whiteboard'
    const link = document.createElement('a')
    link.href = dataUrl
    link.download = `${safeName}.png`
    link.click()
    return dataUrl
  } finally {
    wrapper.remove()
  }
}
