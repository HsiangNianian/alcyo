export type Phase = 'opening' | 'diverging' | 'converging' | 'deciding'
export type BlockType = 'cluster' | 'compare' | 'flow' | 'diagram' | 'matrix'
export type BlockShape = 'auto' | 'underline' | 'frame' | 'callout' | 'cloud' | 'brace'
export type MarkKind = '' | 'circle' | 'underline' | 'highlight' | 'strike'
export type BoardColor = 'ink' | 'red' | 'aux'
export type EdgeKind = 'flow' | 'vs' | 'cause' | 'support'
export type ProviderKind = 'ollama' | 'openai'
export type BoardLanguage = 'auto' | 'zh' | 'en'
export type Quadrant = '' | 'tl' | 'tr' | 'bl' | 'br'
export type NodeShape = '' | 'box' | 'pill' | 'diamond' | 'callout'

export interface CanvasPos {
  x: number
  y: number
}

export interface BoardHeader {
  title: string
  hmw: string
  date: string
  phase: Phase
}

export interface AgendaItem {
  id: string
  text: string
  done: boolean
}

export interface ParkingItem {
  id: string
  text: string
  source_utterance_id?: string | null
}

export interface BlockItem {
  id: string
  text: string
  color: BoardColor
  symbol: string
  votes: number
  starred: boolean
  quadrant?: Quadrant
  node_shape?: NodeShape
  mark?: MarkKind
}

export interface CompareRow {
  left: string
  right: string
}

export interface BoardBlock {
  id: string
  block_type: BlockType
  shape?: BlockShape
  title: string
  color: BoardColor
  items: BlockItem[]
  left_header: string
  right_header: string
  rows: CompareRow[]
  x_axis?: string
  y_axis?: string
  x: number
  y: number
  source_utterance_id?: string | null
  created_at: number
}

export interface BoardEdge {
  id: string
  from_id: string
  to_id: string
  label: string
  kind: EdgeKind
}

export interface DecisionItem {
  id: string
  text: string
  confirmed: boolean
  source_utterance_id?: string | null
}

export interface ActionItem {
  id: string
  text: string
  owner?: string | null
  deadline?: string | null
  done: boolean
  confirmed: boolean
  source_utterance_id?: string | null
}

export interface BoardState {
  header: BoardHeader
  agenda: AgendaItem[]
  parking: ParkingItem[]
  blocks: BoardBlock[]
  edges: BoardEdge[]
  decisions: DecisionItem[]
  actions: ActionItem[]
  layout: Record<string, CanvasPos>
}

export interface Utterance {
  id: string
  speaker: string
  text: string
  source: 'mic' | 'audio' | 'text' | 'replay'
  ts: number
}

export interface TurnTrace {
  utterance: Utterance
  model: string
  provider: ProviderKind
  latency_ms: number
  phase_before: Phase
  phase_after: Phase
  ops: Record<string, unknown>[]
  applied_notes: string[]
  raw_reply: string
  skipped_reason?: string | null
  error?: string | null
}

export interface QualityReport {
  total_elements: number
  block_count: number
  item_count: number
  color_ratio: { ink: number; red: number; aux: number }
  avg_label_len: number
  verbose_items: string[]
  symbol_count: number
  symbols_used: string[]
  action_completeness: number
  decision_confirmed_ratio: number
  zones_filled: Record<string, boolean>
  zones_score: number
  restraint_ratio: number
  warnings: string[]
}

export interface AgentConfig {
  provider: ProviderKind
  base_url: string
  model: string
  think: boolean
  temperature: number
  system_prompt: string
  asr_language: string
  board_language: BoardLanguage
  auto_consolidate: boolean
  context_window?: number
  api_key?: string
}

export interface SessionView {
  id: string
  scenario_id?: string | null
  replay_index: number
  board: BoardState
  transcript: Utterance[]
  traces: TurnTrace[]
  quality: QualityReport
  config: AgentConfig
}

export interface ScenarioMeta {
  id: string
  name: string
  description: string
  language: string
  turn_count: number
}

export interface HealthInfo {
  ok: boolean
  ollama_reachable: boolean
  ollama_models: string[]
  asr: {
    model: string
    loaded: boolean
    loading: boolean
    error?: string | null
    device: string
  }
  default_prompt: string
}

export interface BoardPatchPayload {
  action:
    | 'move_block'
    | 'move_node'
    | 'toggle_agenda'
    | 'toggle_action'
    | 'confirm_decision'
    | 'confirm_action'
    | 'vote_item'
    | 'star_item'
    | 'mark_item'
    | 'relayout'
    | 'edit_block_title'
    | 'edit_header'
    | 'delete_block'
    | 'delete_item'
    | 'delete_agenda'
    | 'delete_parking'
    | 'delete_decision'
    | 'delete_action'
  id?: string
  block_id?: string
  x?: number
  y?: number
  text?: string
  title?: string
  hmw?: string
  mark?: MarkKind
  delta?: number
}
