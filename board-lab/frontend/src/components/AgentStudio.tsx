import { Activity, AudioLines, CheckCircle2, Play, RefreshCw, Send, Sliders, Square, Upload } from 'lucide-react'
import { useEffect, useState } from 'react'
import type { AgentConfig, HealthInfo, ScenarioMeta, SessionView } from '../types'

interface AgentStudioProps {
  session: SessionView
  health: HealthInfo | null
  scenarios: ScenarioMeta[]
  busy: boolean
  autoPlaying: boolean
  vadSpeaking: boolean
  onSendUtterance: (speaker: string, text: string) => void
  onReplayStep: (scenarioId: string) => void
  onToggleAutoPlay: (scenarioId: string) => void
  onUploadAudio: (file: File, speaker: string) => void
  onSaveConfig: (patch: Partial<AgentConfig>) => Promise<void>
  onRerunAll: () => Promise<void>
}

type TabKey = 'input' | 'trace' | 'quality' | 'prompt'

export default function AgentStudio({
  session,
  health,
  scenarios,
  busy,
  autoPlaying,
  vadSpeaking,
  onSendUtterance,
  onReplayStep,
  onToggleAutoPlay,
  onUploadAudio,
  onSaveConfig,
  onRerunAll,
}: AgentStudioProps) {
  const [tab, setTab] = useState<TabKey>('input')
  const [scenarioId, setScenarioId] = useState(scenarios[0]?.id || 'office_allocation_real')
  const [speaker, setSpeaker] = useState('我')
  const [text, setText] = useState('')
  const [draftCfg, setDraftCfg] = useState<AgentConfig>(session.config)
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    setDraftCfg(session.config)
  }, [session.config])

  useEffect(() => {
    if (!scenarioId && scenarios.length) {
      setScenarioId(scenarios[0].id)
    }
  }, [scenarios, scenarioId])

  const activeScenario = scenarios.find((s) => s.id === scenarioId)
  const q = session.quality

  const submitText = (e: React.FormEvent) => {
    e.preventDefault()
    if (!text.trim() || busy) return
    onSendUtterance(speaker.trim() || '我', text.trim())
    setText('')
  }

  const handleFile = (e: React.ChangeEvent<HTMLInputElement>) => {
    const f = e.target.files?.[0]
    if (f) {
      onUploadAudio(f, speaker.trim() || '音频')
      e.target.value = ''
    }
  }

  const handleSaveAndRerun = async (rerun: boolean) => {
    setSaving(true)
    try {
      await onSaveConfig(draftCfg)
      if (rerun && session.transcript.length > 0) {
        await onRerunAll()
      }
    } finally {
      setSaving(false)
    }
  }

  const models = health?.ollama_models?.length ? health.ollama_models : ['qwen3.5:4b']

  return (
    <aside className="studio">
      <nav className="studio-tabs" aria-label="Agent 调试台">
        <button type="button" className={`st-tab ${tab === 'input' ? 'is-active' : ''}`} onClick={() => setTab('input')}>
          <AudioLines size={13} />
          <span>语音</span>
        </button>
        <button type="button" className={`st-tab ${tab === 'trace' ? 'is-active' : ''}`} onClick={() => setTab('trace')}>
          <Activity size={13} />
          <span>轨迹</span>
        </button>
        <button type="button" className={`st-tab ${tab === 'quality' ? 'is-active' : ''}`} onClick={() => setTab('quality')}>
          <CheckCircle2 size={13} />
          <span>体检</span>
        </button>
        <button type="button" className={`st-tab ${tab === 'prompt' ? 'is-active' : ''}`} onClick={() => setTab('prompt')}>
          <Sliders size={13} />
          <span>Prompt</span>
        </button>
      </nav>

      <div className="studio-body">
        {tab === 'input' && (
          <>
            <div className="st-card">
              <div className="st-label">
                <span>内置会议剧本回放</span>
                <span>{session.scenario_id === scenarioId ? `${session.replay_index}/${activeScenario?.turn_count ?? 0}` : `0/${activeScenario?.turn_count ?? 0}`}</span>
              </div>
              <select
                className="st-select"
                value={scenarioId}
                onChange={(e) => setScenarioId(e.target.value)}
              >
                {scenarios.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name} ({s.turn_count} 轮)
                  </option>
                ))}
              </select>
              {activeScenario && <p className="sc-desc">{activeScenario.description}</p>}
              <div className="st-row">
                <button
                  type="button"
                  className="st-btn flex1"
                  disabled={busy || autoPlaying}
                  onClick={() => onReplayStep(scenarioId)}
                >
                  <Play size={13} />
                  <span>下一句</span>
                </button>
                <button
                  type="button"
                  className={`st-btn flex1 ${autoPlaying ? 'is-red' : 'is-dark'}`}
                  onClick={() => onToggleAutoPlay(scenarioId)}
                >
                  {autoPlaying ? <Square size={12} /> : <Play size={13} />}
                  <span>{autoPlaying ? '停止播放' : '自动连续播放'}</span>
                </button>
              </div>
            </div>

            <div className="st-card">
              <div className="st-label">
                <span>语音与手动输入</span>
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                  <i className={`vad-dot ${vadSpeaking ? 'is-speaking' : ''}`} />
                  {vadSpeaking ? '检测到人声' : `ASR: ${health?.asr.loaded ? '已加载' : '按需加载'}`}
                </span>
              </div>
              <form onSubmit={submitText} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div className="st-row">
                  <input
                    className="st-input"
                    style={{ width: 92 }}
                    value={speaker}
                    onChange={(e) => setSpeaker(e.target.value)}
                    placeholder="发言人"
                  />
                  <input
                    className="st-input"
                    value={text}
                    onChange={(e) => setText(e.target.value)}
                    placeholder="输入一句话，模拟现场发言…"
                  />
                  <button type="submit" className="st-btn is-dark" disabled={busy || !text.trim()} aria-label="发送">
                    <Send size={13} />
                  </button>
                </div>
              </form>
              <label className="st-btn" style={{ cursor: 'pointer' }}>
                <Upload size={13} />
                <span>上传音频文件转写上板（wav/mp3/m4a）</span>
                <input type="file" accept="audio/*" hidden onChange={handleFile} />
              </label>
            </div>

            <div className="zone-sec">
              <div className="zone-h">
                <span>实时转写记录</span>
                <span>{session.transcript.length} 条</span>
              </div>
              <div className="utt-list">
                {session.transcript.length === 0 ? (
                  <p className="zone-empty">还没有发言记录。播放剧本或点顶部「实时麦」开始。</p>
                ) : (
                  session.transcript
                    .slice()
                    .reverse()
                    .map((u) => (
                      <div key={u.id} className="utt-item">
                        <div className="utt-head">
                          <span className="utt-speaker">{u.speaker}</span>
                          <span>{u.id} · {u.source}</span>
                        </div>
                        <div>{u.text}</div>
                      </div>
                    ))
                )}
              </div>
            </div>
          </>
        )}

        {tab === 'trace' && (
          <div className="trace-list">
            {session.traces.length === 0 ? (
              <p className="zone-empty">每轮调用本地 Qwen 的耗时、阶段切换与 JSON Op 会实时记录在这里。</p>
            ) : (
              session.traces
                .slice()
                .reverse()
                .map((tr) => (
                  <div key={tr.utterance.id} className="trace-item">
                    <div className="trace-head">
                      <span>{tr.utterance.id} · {tr.phase_before} → {tr.phase_after}</span>
                      {tr.error ? (
                        <span className="trace-err">失败</span>
                      ) : tr.skipped_reason ? (
                        <span className="trace-skip">跳过 ({tr.skipped_reason})</span>
                      ) : (
                        <span className="trace-ms">{tr.latency_ms} ms</span>
                      )}
                    </div>
                    <div style={{ fontSize: 12, color: 'var(--ink2)' }}>
                      <b>{tr.utterance.speaker}：</b>{tr.utterance.text}
                    </div>
                    <ul className="trace-notes">
                      {tr.applied_notes.map((n, i) => (
                        <li key={i}>{n}</li>
                      ))}
                    </ul>
                    {tr.ops.length > 0 && (
                      <pre className="trace-json">{JSON.stringify(tr.ops, null, 2)}</pre>
                    )}
                  </div>
                ))
            )}
          </div>
        )}

        {tab === 'quality' && (
          <>
            <div className="st-card">
              <div className="st-label">
                <span>三色占比体检</span>
                <span>目标 70 / 15 / 15</span>
              </div>
              <div className="ratio-bar">
                <div className="rb-ink" style={{ width: `${q.color_ratio.ink}%` }} />
                <div className="rb-red" style={{ width: `${q.color_ratio.red}%` }} />
                <div className="rb-aux" style={{ width: `${q.color_ratio.aux}%` }} />
              </div>
              <div className="ratio-legend">
                <span>主色 {q.color_ratio.ink}%</span>
                <span style={{ color: 'var(--red2)' }}>强调 {q.color_ratio.red}%</span>
                <span style={{ color: 'var(--aux)' }}>辅助 {q.color_ratio.aux}%</span>
              </div>
            </div>

            <div className="metric-grid">
              <div className="metric-box">
                <div className="metric-val">{q.block_count}块/{q.item_count}条</div>
                <div className="metric-k">主题密度（建议 3~6 块）</div>
              </div>
              <div className="metric-box">
                <div className="metric-val">{q.zones_score}/4</div>
                <div className="metric-k">四区完整度</div>
              </div>
              <div className="metric-box">
                <div className="metric-val">{q.avg_label_len}字</div>
                <div className="metric-k">要点平均长度</div>
              </div>
              <div className="metric-box">
                <div className="metric-val">{q.action_completeness}%</div>
                <div className="metric-k">待办 Owner+DDL</div>
              </div>
            </div>

            <div className="st-card">
              <div className="st-label">
                <span>已使用标准符号</span>
                <span>{q.symbol_count} 种</span>
              </div>
              {q.symbols_used.length === 0 ? (
                <p className="sc-desc">暂无符号使用</p>
              ) : (
                <div className="sym-chips">
                  {q.symbols_used.map((s) => (
                    <span key={s} className="sym-chip">{s}</span>
                  ))}
                </div>
              )}
            </div>

            <div className="st-card">
              <div className="st-label"><span>#570 合规提示</span></div>
              {q.warnings.length === 0 ? (
                <div className="ok-banner">当前板书符合 #570 通用引导规范！</div>
              ) : (
                q.warnings.map((w, i) => (
                  <div key={i} className="warn-item">{w}</div>
                ))
              )}
            </div>
          </>
        )}

        {tab === 'prompt' && (
          <>
            <div className="st-card">
              <div className="st-label"><span>推理引擎与模型</span></div>
              <div className="st-row">
                <select
                  className="st-select"
                  value={draftCfg.provider}
                  onChange={(e) => {
                    const p = e.target.value as 'ollama' | 'openai'
                    setDraftCfg({
                      ...draftCfg,
                      provider: p,
                      base_url: p === 'ollama' ? 'http://127.0.0.1:11434' : 'http://127.0.0.1:8080',
                    })
                  }}
                >
                  <option value="ollama">Ollama（本地）</option>
                  <option value="openai">OpenAI 兼容 / llama-server</option>
                </select>
                {draftCfg.provider === 'ollama' ? (
                  <select
                    className="st-select"
                    value={draftCfg.model}
                    onChange={(e) => setDraftCfg({ ...draftCfg, model: e.target.value })}
                  >
                    {models.map((m) => (
                      <option key={m} value={m}>{m}</option>
                    ))}
                  </select>
                ) : (
                  <input
                    className="st-input"
                    value={draftCfg.model}
                    onChange={(e) => setDraftCfg({ ...draftCfg, model: e.target.value })}
                    placeholder="model name"
                  />
                )}
              </div>
              <input
                className="st-input"
                value={draftCfg.base_url}
                onChange={(e) => setDraftCfg({ ...draftCfg, base_url: e.target.value })}
                placeholder="Base URL"
              />
              {draftCfg.provider === 'openai' && (
                <input
                  type="password"
                  className="st-input"
                  value={draftCfg.api_key ?? ''}
                  onChange={(e) => setDraftCfg({ ...draftCfg, api_key: e.target.value })}
                  placeholder="API Key（留空读 OPENAI_API_KEY）"
                  autoComplete="off"
                />
              )}
              <div className="st-row" style={{ justifyContent: 'space-between', fontSize: 12 }}>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                  板书语言
                  <select
                    className="st-select"
                    style={{ width: 98, padding: '4px 6px' }}
                    value={draftCfg.board_language}
                    onChange={(e) => setDraftCfg({ ...draftCfg, board_language: e.target.value as 'auto' | 'zh' | 'en' })}
                  >
                    <option value="auto">跟随会议</option>
                    <option value="zh">强制中文</option>
                    <option value="en">强制 English</option>
                  </select>
                </label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                  上下文
                  <select
                    className="st-select"
                    style={{ width: 82, padding: '4px 6px' }}
                    value={draftCfg.context_window ?? 8192}
                    onChange={(e) => setDraftCfg({ ...draftCfg, context_window: Number(e.target.value) })}
                  >
                    <option value={4096}>4K</option>
                    <option value={8192}>8K</option>
                    <option value={16384}>16K</option>
                    <option value={32768}>32K</option>
                  </select>
                </label>
              </div>
              <div className="st-row" style={{ justifyContent: 'space-between', fontSize: 12 }}>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={draftCfg.auto_consolidate}
                    onChange={(e) => setDraftCfg({ ...draftCfg, auto_consolidate: e.target.checked })}
                  />
                  自动归并整理
                </label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={draftCfg.think}
                    onChange={(e) => setDraftCfg({ ...draftCfg, think: e.target.checked })}
                  />
                  Thinking（较慢）
                </label>
              </div>
              <div className="st-row" style={{ justifyContent: 'space-between', fontSize: 12 }}>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, width: '100%' }}>
                  温度 {draftCfg.temperature}
                  <input
                    type="range"
                    min="0"
                    max="1"
                    step="0.05"
                    value={draftCfg.temperature}
                    onChange={(e) => setDraftCfg({ ...draftCfg, temperature: Number(e.target.value) })}
                    style={{ flex: 1 }}
                  />
                </label>
              </div>
            </div>

            <div className="st-card">
              <div className="st-label">
                <span>Facilitator System Prompt</span>
                <button
                  type="button"
                  className="icon-btn"
                  style={{ fontSize: 11 }}
                  onClick={() => health?.default_prompt && setDraftCfg({ ...draftCfg, system_prompt: health.default_prompt })}
                >
                  恢复默认
                </button>
              </div>
              <textarea
                className="st-textarea"
                rows={14}
                value={draftCfg.system_prompt}
                onChange={(e) => setDraftCfg({ ...draftCfg, system_prompt: e.target.value })}
              />
              <div className="st-row">
                <button type="button" className="st-btn flex1" disabled={saving || busy} onClick={() => handleSaveAndRerun(false)}>
                  保存配置
                </button>
                <button type="button" className="st-btn is-dark flex1" disabled={saving || busy} onClick={() => handleSaveAndRerun(true)}>
                  <RefreshCw size={13} />
                  <span>应用并重跑整场</span>
                </button>
              </div>
            </div>
          </>
        )}
      </div>
    </aside>
  )
}
