import { Download, FileText, Mic, MicOff, PanelRightClose, PanelRightOpen, RotateCcw, Sparkles, Wand2 } from 'lucide-react'
import type { Phase } from '../types'

interface TopBarProps {
  phase: Phase
  model: string
  busy: boolean
  busyLabel: string
  micActive: boolean
  micLevel: number
  studioOpen: boolean
  onToggleMic: () => void
  onTidy: () => void
  onExportPng: () => void
  onExportMd: () => void
  onReset: () => void
  onToggleStudio: () => void
}

const PHASES: { key: Phase; label: string }[] = [
  { key: 'opening', label: '开场' },
  { key: 'diverging', label: '发散' },
  { key: 'converging', label: '收敛' },
  { key: 'deciding', label: '决议' },
]

export default function TopBar({
  phase,
  model,
  busy,
  busyLabel,
  micActive,
  micLevel,
  studioOpen,
  onToggleMic,
  onTidy,
  onExportPng,
  onExportMd,
  onReset,
  onToggleStudio,
}: TopBarProps) {
  return (
    <header className="topbar">
      <div className="tb-left">
        <div className="brand">
          <span className="brand-mark" aria-hidden="true">
            <Sparkles size={14} />
          </span>
          <span>Alcyo Board Lab</span>
          <span className="brand-tag">#570</span>
        </div>
        <div className="phase-pills" role="status" aria-label="会议阶段">
          {PHASES.map((p) => (
            <span
              key={p.key}
              data-phase={p.key}
              className={`phase-pill ${phase === p.key ? 'is-active' : ''}`}
            >
              {p.label}
            </span>
          ))}
        </div>
      </div>

      <div className="tb-center">
        {busy && <span className="status-chip">{busyLabel || '思考中…'}</span>}
      </div>

      <div className="tb-right">
        <span className="model-chip" title="当前本地板书模型">
          {model}
        </span>
        <button
          type="button"
          className="tb-btn"
          disabled={busy}
          onClick={onTidy}
          title="执行 Facilitator 归并整理（去重、合并同类、纠错拼写、平衡三色）"
        >
          <Wand2 size={14} />
          <span>整理板面</span>
        </button>
        <button
          type="button"
          className={`tb-btn ${micActive ? 'is-mic-live' : 'is-primary'}`}
          onClick={onToggleMic}
          title={micActive ? '停止麦克风收音' : '开启实时麦克风收音'}
        >
          {micActive ? <MicOff size={14} /> : <Mic size={14} />}
          <span>{micActive ? '收音中' : '实时麦'}</span>
          {micActive && (
            <span className="vu-bar" aria-hidden="true">
              <span className="vu-fill" style={{ width: `${Math.min(100, Math.round(micLevel * 100))}%` }} />
            </span>
          )}
        </button>
        <button type="button" className="tb-btn" onClick={onExportPng} title="导出高清 PNG 白板快照">
          <Download size={14} />
          <span>PNG</span>
        </button>
        <button type="button" className="tb-btn" onClick={onExportMd} title="导出 Markdown 纪要">
          <FileText size={14} />
          <span>MD</span>
        </button>
        <button type="button" className="tb-btn" onClick={onReset} title="清空白板">
          <RotateCcw size={14} />
        </button>
        <button
          type="button"
          className="tb-btn"
          onClick={onToggleStudio}
          title={studioOpen ? '收起调试台' : '展开调试台'}
        >
          {studioOpen ? <PanelRightClose size={14} /> : <PanelRightOpen size={14} />}
        </button>
      </div>
    </header>
  )
}
