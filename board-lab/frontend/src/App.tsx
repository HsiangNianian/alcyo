import { useCallback, useEffect, useRef, useState } from 'react'
import AgentStudio from './components/AgentStudio'
import TopBar from './components/TopBar'
import Whiteboard from './components/Whiteboard'
import type { AgentConfig, BoardPatchPayload, HealthInfo, ScenarioMeta, SessionView } from './types'
import { exportWhiteboardPng } from './utils/exportPng'

function downsampleTo16kInt16(input: Float32Array, inputRate: number): Int16Array {
  if (inputRate === 16000) {
    const out = new Int16Array(input.length)
    for (let i = 0; i < input.length; i++) {
      const s = Math.max(-1, Math.min(1, input[i]))
      out[i] = s < 0 ? s * 0x8000 : s * 0x7fff
    }
    return out
  }
  const ratio = inputRate / 16000
  const outLen = Math.round(input.length / ratio)
  const out = new Int16Array(outLen)
  for (let i = 0; i < outLen; i++) {
    const idx = Math.min(input.length - 1, Math.round(i * ratio))
    const s = Math.max(-1, Math.min(1, input[idx]))
    out[i] = s < 0 ? s * 0x8000 : s * 0x7fff
  }
  return out
}

export default function App() {
  const [session, setSession] = useState<SessionView | null>(null)
  const [health, setHealth] = useState<HealthInfo | null>(null)
  const [scenarios, setScenarios] = useState<ScenarioMeta[]>([])
  const [busy, setBusy] = useState(false)
  const [busyLabel, setBusyLabel] = useState('')
  const [studioOpen, setStudioOpen] = useState(true)
  const [autoPlaying, setAutoPlaying] = useState(false)
  const [micActive, setMicActive] = useState(false)
  const [micLevel, setMicLevel] = useState(0)
  const [vadSpeaking, setVadSpeaking] = useState(false)

  const autoRef = useRef<{ running: boolean; scenarioId: string }>({ running: false, scenarioId: 'brainstorm_10for10' })
  const audioCtxRef = useRef<AudioContext | null>(null)
  const streamRef = useRef<MediaStream | null>(null)
  const audioWsRef = useRef<WebSocket | null>(null)

  // Initial session bootstrap (supports ?session=xxx to share or inspect a live board)
  useEffect(() => {
    let alive = true
    ;(async () => {
      const [hRes, sRes] = await Promise.all([fetch('/api/health'), fetch('/api/scenarios')])
      if (!alive) return
      const h = (await hRes.json()) as HealthInfo
      const sc = (await sRes.json()) as { scenarios: ScenarioMeta[] }
      setHealth(h)
      setScenarios(sc.scenarios)

      const params = new URLSearchParams(window.location.search)
      const existingId = params.get('session')
      let sess: SessionView | null = null
      if (existingId) {
        const er = await fetch(`/api/sessions/${existingId}`)
        if (er.ok) sess = (await er.json()) as SessionView
      }
      if (!sess) {
        const cr = await fetch('/api/sessions', { method: 'POST' })
        sess = (await cr.json()) as SessionView
        window.history.replaceState({}, '', `?session=${sess.id}`)
      }
      if (alive) setSession(sess)
    })()
    return () => {
      alive = false
    }
  }, [])

  // WebSocket live push
  useEffect(() => {
    if (!session?.id) return
    const proto = window.location.protocol === 'https:' ? 'wss' : 'ws'
    const ws = new WebSocket(`${proto}://${window.location.host}/ws/session/${session.id}`)
    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data)
        if (msg.type === 'state' && msg.session) {
          setSession(msg.session as SessionView)
        } else if (msg.type === 'status') {
          setBusy(Boolean(msg.busy))
          setBusyLabel(msg.label || '')
        } else if (msg.type === 'vad') {
          setVadSpeaking(Boolean(msg.speaking))
        }
      } catch {
        // ignore malformed push
      }
    }
    return () => ws.close()
  }, [session?.id])

  const sendUtterance = useCallback(async (speaker: string, text: string) => {
    if (!session) return
    setBusy(true)
    setBusyLabel(`正在提炼：${text.slice(0, 16)}…`)
    try {
      const res = await fetch(`/api/sessions/${session.id}/utterance`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ speaker, text, source: 'text' }),
      })
      if (res.ok) {
        const data = await res.json()
        setSession(data.session)
      }
    } finally {
      setBusy(false)
      setBusyLabel('')
    }
  }, [session])

  const replayStep = useCallback(async (scenarioId: string): Promise<boolean> => {
    if (!session) return true
    setBusy(true)
    try {
      const res = await fetch(`/api/sessions/${session.id}/replay-step`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ scenario_id: scenarioId }),
      })
      if (!res.ok) return true
      const data = await res.json()
      setSession(data.session)
      return Boolean(data.done)
    } finally {
      setBusy(false)
      setBusyLabel('')
    }
  }, [session])

  const toggleAutoPlay = useCallback((scenarioId: string) => {
    if (autoRef.current.running) {
      autoRef.current.running = false
      setAutoPlaying(false)
      return
    }
    autoRef.current = { running: true, scenarioId }
    setAutoPlaying(true)
    ;(async () => {
      while (autoRef.current.running) {
        const done = await replayStep(autoRef.current.scenarioId)
        if (done) break
        await new Promise((r) => setTimeout(r, 450))
      }
      autoRef.current.running = false
      setAutoPlaying(false)
    })()
  }, [replayStep])

  const uploadAudio = useCallback(async (file: File, speaker: string) => {
    if (!session) return
    const fd = new FormData()
    fd.append('file', file)
    setBusy(true)
    setBusyLabel('本地 ASR 转写音频中…')
    try {
      const res = await fetch(
        `/api/sessions/${session.id}/audio?speaker=${encodeURIComponent(speaker)}&language=${encodeURIComponent(session.config.asr_language)}`,
        { method: 'POST', body: fd },
      )
      if (res.ok) {
        const data = await res.json()
        setSession(data.session)
      }
    } finally {
      setBusy(false)
      setBusyLabel('')
    }
  }, [session])

  const patchBoard = useCallback(async (patch: BoardPatchPayload) => {
    if (!session) return
    const SPECIAL = new Set(['hmw', 'agenda', 'parking', 'decisions', 'actions'])
    // Optimistically apply immediately so drag / edit / mark feel instant and NEVER snap back!
    setSession((prev) => {
      if (!prev) return prev
      const b = structuredClone(prev.board)
      if ((patch.action === 'move_node' || patch.action === 'move_block') && patch.id && patch.x != null && patch.y != null) {
        if (SPECIAL.has(patch.id)) {
          b.layout = { ...(b.layout || {}), [patch.id]: { x: patch.x, y: patch.y } }
        } else {
          const blk = b.blocks.find((x) => x.id === patch.id)
          if (blk) {
            blk.x = patch.x
            blk.y = patch.y
          }
        }
      } else if (patch.action === 'edit_header') {
        if (patch.title != null) b.header.title = patch.title
        if (patch.hmw != null) b.header.hmw = patch.hmw
      } else if (patch.action === 'toggle_agenda' && patch.id) {
        const a = b.agenda.find((x) => x.id === patch.id)
        if (a) a.done = !a.done
      } else if (patch.action === 'toggle_action' && patch.id) {
        const t = b.actions.find((x) => x.id === patch.id)
        if (t) t.done = !t.done
      } else if (patch.action === 'confirm_decision' && patch.id) {
        const d = b.decisions.find((x) => x.id === patch.id)
        if (d) d.confirmed = !d.confirmed
      } else if (patch.action === 'vote_item' && patch.id) {
        for (const blk of b.blocks) {
          const it = blk.items.find((x) => x.id === patch.id)
          if (it) it.votes = Math.max(0, it.votes + (patch.delta ?? 1))
        }
      } else if (patch.action === 'star_item' && patch.id) {
        for (const blk of b.blocks) {
          const it = blk.items.find((x) => x.id === patch.id)
          if (it) it.starred = !it.starred
        }
      } else if (patch.action === 'mark_item' && patch.id) {
        for (const blk of b.blocks) {
          if (patch.block_id && blk.id !== patch.block_id) continue
          const it = blk.items.find((x) => x.id === patch.id)
          if (it) it.mark = patch.mark ?? ''
        }
      } else if (patch.action === 'delete_block' && patch.id) {
        b.blocks = b.blocks.filter((x) => x.id !== patch.id)
        b.edges = b.edges.filter((e) => e.from_id !== patch.id && e.to_id !== patch.id)
      } else if (patch.action === 'delete_item' && patch.id) {
        for (const blk of b.blocks) blk.items = blk.items.filter((x) => x.id !== patch.id)
      } else if (patch.action === 'delete_agenda' && patch.id) {
        b.agenda = b.agenda.filter((x) => x.id !== patch.id)
      } else if (patch.action === 'delete_parking' && patch.id) {
        b.parking = b.parking.filter((x) => x.id !== patch.id)
      } else if (patch.action === 'delete_decision' && patch.id) {
        b.decisions = b.decisions.filter((x) => x.id !== patch.id)
      } else if (patch.action === 'delete_action' && patch.id) {
        b.actions = b.actions.filter((x) => x.id !== patch.id)
      }
      return { ...prev, board: b }
    })

    try {
      const res = await fetch(`/api/sessions/${session.id}/board`, {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(patch),
      })
      if (res.ok) {
        setSession(await res.json())
      }
    } catch {
      // Keep optimistic local position/edit intact even if offline or backend restarted
    }
  }, [session])

  const saveConfig = useCallback(async (patch: Partial<AgentConfig>) => {
    if (!session) return
    const res = await fetch(`/api/sessions/${session.id}/config`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(patch),
    })
    if (res.ok) setSession(await res.json())
  }, [session])

  const rerunAll = useCallback(async () => {
    if (!session) return
    setBusy(true)
    setBusyLabel('正在用新 Prompt 重跑整场会议…')
    try {
      const res = await fetch(`/api/sessions/${session.id}/rerun`, { method: 'POST' })
      if (res.ok) setSession(await res.json())
    } finally {
      setBusy(false)
      setBusyLabel('')
    }
  }, [session])

  const resetBoard = useCallback(async () => {
    if (!session) return
    autoRef.current.running = false
    setAutoPlaying(false)
    const res = await fetch(`/api/sessions/${session.id}/reset`, { method: 'POST' })
    if (res.ok) setSession(await res.json())
  }, [session])

  const exportMd = useCallback(async () => {
    if (!session) return
    const res = await fetch(`/api/sessions/${session.id}/export/markdown`)
    const md = await res.text()
    const blob = new Blob([md], { type: 'text/markdown;charset=utf-8' })
    const a = document.createElement('a')
    a.href = URL.createObjectURL(blob)
    a.download = `${session.board.header.title || 'board'}.md`
    a.click()
    URL.revokeObjectURL(a.href)
  }, [session])

  // True WYSIWYG 2x PNG export of the actual hand-drawn DOM + SVG + embedded Alcyo fonts
  const exportPng = useCallback(async () => {
    if (!session) return
    const rootEl = document.getElementById('whiteboard-export-root')
    if (!rootEl) return
    setBusy(true)
    setBusyLabel('正在导出高清原画 PNG…')
    try {
      await exportWhiteboardPng(rootEl, session.board.header.title || 'board')
    } catch (err) {
      alert(`导出 PNG 失败：${err instanceof Error ? err.message : String(err)}`)
    } finally {
      setBusy(false)
      setBusyLabel('')
    }
  }, [session])

  const tidyBoard = useCallback(async () => {
    if (!session) return
    setBusy(true)
    setBusyLabel('正在归并整理板面…')
    try {
      const res = await fetch(`/api/sessions/${session.id}/consolidate`, { method: 'POST' })
      if (res.ok) {
        const data = await res.json()
        setSession(data.session)
      }
    } finally {
      setBusy(false)
      setBusyLabel('')
    }
  }, [session])

  const stopMic = useCallback(() => {
    try {
      audioWsRef.current?.send('flush')
      audioWsRef.current?.close()
    } catch {
      // ignore
    }
    audioWsRef.current = null
    streamRef.current?.getTracks().forEach((t) => t.stop())
    streamRef.current = null
    audioCtxRef.current?.close()
    audioCtxRef.current = null
    setMicActive(false)
    setMicLevel(0)
    setVadSpeaking(false)
  }, [])

  const toggleMic = useCallback(async () => {
    if (!session) return
    if (micActive) {
      stopMic()
      return
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true })
      const proto = window.location.protocol === 'https:' ? 'wss' : 'ws'
      const ws = new WebSocket(
        `${proto}://${window.location.host}/ws/audio/${session.id}?language=${encodeURIComponent(session.config.asr_language)}&speaker=${encodeURIComponent('我')}`,
      )
      ws.binaryType = 'arraybuffer'
      const ctx = new AudioContext()
      const src = ctx.createMediaStreamSource(stream)
      const proc = ctx.createScriptProcessor(4096, 1, 1)
      proc.onaudioprocess = (ev) => {
        const ch = ev.inputBuffer.getChannelData(0)
        let sum = 0
        for (let i = 0; i < ch.length; i++) sum += ch[i] * ch[i]
        const rms = Math.sqrt(sum / ch.length)
        setMicLevel(Math.min(1, rms * 6))
        if (ws.readyState === WebSocket.OPEN) {
          const pcm16 = downsampleTo16kInt16(ch, ctx.sampleRate)
          ws.send(pcm16.buffer)
        }
      }
      src.connect(proc)
      proc.connect(ctx.destination)
      streamRef.current = stream
      audioCtxRef.current = ctx
      audioWsRef.current = ws
      setMicActive(true)
    } catch (err) {
      alert(`无法开启麦克风：${err instanceof Error ? err.message : String(err)}`)
      stopMic()
    }
  }, [session, micActive, stopMic])

  if (!session) {
    return (
      <div style={{ display: 'grid', placeItems: 'center', height: '100%', color: 'var(--ink2)', fontSize: 14 }}>
        正在连接本地 Board Lab 后端…
      </div>
    )
  }

  return (
    <div className="app-shell">
      <TopBar
        phase={session.board.header.phase}
        model={session.config.model}
        busy={busy}
        busyLabel={busyLabel}
        micActive={micActive}
        micLevel={micLevel}
        studioOpen={studioOpen}
        onToggleMic={toggleMic}
        onTidy={tidyBoard}
        onExportPng={exportPng}
        onExportMd={exportMd}
        onReset={resetBoard}
        onToggleStudio={() => setStudioOpen((v) => !v)}
      />
      <div className="workspace">
        <Whiteboard board={session.board} boardLanguage={session.config.board_language} onPatch={patchBoard} />
        {studioOpen && (
          <AgentStudio
            session={session}
            health={health}
            scenarios={scenarios}
            busy={busy}
            autoPlaying={autoPlaying}
            vadSpeaking={vadSpeaking}
            onSendUtterance={sendUtterance}
            onReplayStep={replayStep}
            onToggleAutoPlay={toggleAutoPlay}
            onUploadAudio={uploadAudio}
            onSaveConfig={saveConfig}
            onRerunAll={rerunAll}
          />
        )}
      </div>
    </div>
  )
}
