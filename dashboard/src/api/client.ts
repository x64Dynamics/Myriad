export interface Vec3d {
  x: number;
  y: number;
  z: number;
}

export interface BlockPos {
  x: number;
  y: number;
  z: number;
}

export interface ItemStackDto {
  slot: number;
  item_id: string;
  count: number;
  max_count: number;
  category: string;
  nested_items: [string, number][];
}

export interface BotRoleProfile {
  preset_name: string;
  weights: Record<string, number>;
  strict_specialist: boolean;
  interruptible_threshold: number;
  preferred_loadout: string[];
}

export interface BotPersona {
  name: string;
  archetype: string;
  traits: string[];
  greeting_style: string;
  catchphrase_topics: string[];
}

export interface ConnectedBot {
  bot_id: string;
  bot_name: string;
  body_kind: string;
  mc_version: string;
  loader: string;
  dimension: string;
  pos: Vec3d;
  yaw: number;
  pitch: number;
  health: number;
  food: number;
  role: BotRoleProfile;
  active_task: string | null;
  paused: boolean;
  slots: ItemStackDto[];
  active_waypoints: { pos: BlockPos }[];
  mood?: string;
  activity?: string;
  camera_source?: string;
  persona?: BotPersona | null;
}

export interface PlayerLiveState {
  name: string;
  dimension: string;
  pos: Vec3d;
  yaw: number;
  pitch: number;
  health: number;
  food: number;
  updated_at_ms: number;
}

export interface WorldEnvState {
  world_time: number;
  is_day: boolean;
  raining: boolean;
}

export interface AiConfigView {
  backend: string;
  base_url: string;
  model: string;
  api_key_configured: boolean;
  autonomy_enabled: boolean;
  chatter_mode: string;
  sidecar_connected: boolean;
}

export interface MapCellSample {
  x: number;
  y: number;
  z: number;
  block_id: string;
  traits: number;
}

export interface ChatFeedEntry {
  id: number;
  sender: string;
  text: string;
  kind: string;
  timestamp_ms: number;
}

export interface StorageEntry {
  container_id: string;
  container_kind: string;
  dimension: string;
  pos: BlockPos;
  label: string;
  item_id: string;
  count: number;
  category: string;
  mod_id: string;
}

export interface ZoneRecord {
  name: string;
  kind: string;
  dimension: string;
  min: BlockPos;
  max: BlockPos;
}

export interface StockRule {
  item_id: string;
  target_qty: number;
  priority: number;
  is_player_kit: boolean;
}

export interface LanWorldEntry {
  motd: string;
  address: string;
  port: number;
  discovered_at_ms: number;
}

export interface GuiWidgetInfo {
  index: number;
  class: string;
  text: string;
  x: number;
  y: number;
  width: number;
  height: number;
  active: boolean;
  visible: boolean;
  focused?: boolean;
  value?: string;
}

export interface GuiSlotInfo {
  index: number;
  x?: number;
  y?: number;
  item: string;
  count: number;
}

export interface UniversalBotState {
  gui: {
    screen_open?: boolean;
    screen_class?: string;
    screen_title?: string;
    screen_width?: number;
    screen_height?: number;
    container_id?: number;
    panel_left?: number;
    panel_top?: number;
    widgets?: GuiWidgetInfo[];
    slots?: GuiSlotInfo[];
  };
  settings: Record<string, unknown>;
  session: Record<string, unknown>;
  worlds: {
    worlds?: {
      id: string;
      name: string;
      game_mode: string;
      hardcore: boolean;
      last_played: number;
    }[];
  };
  lan_worlds: {
    servers?: { motd: string; address: string }[];
  };
  last_result: Record<string, unknown>;
  updated_at_ms: number;
}

export interface RankedStrategy {
  strategy: {
    id: string;
    name: string;
    kind: string;
    setup_minutes: number;
    yield_per_minute: number;
    power_fe_tick: number;
    risk_score: number;
  };
  eligible: boolean;
  ineligible_reason: string | null;
  overall_score: number;
  estimated_total_minutes: number;
  summary: string;
}

export interface HtnStepDto {
  label: string;
  status: string;
}

export interface HtnPlanDto {
  plan_id: string;
  contract_id: string;
  title: string;
  bot_name: string;
  dimension: string;
  current_step: number;
  steps: HtnStepDto[];
  status: string;
  detour_injected: boolean;
  updated_at_ms: number;
}

export interface PendingApprovalDto {
  approval_id: string;
  requester: string;
  action_summary: string;
  item_id: string;
  qty: number;
  status: string;
  created_at_ms: number;
}

export interface PlayerObservationDto {
  id: number;
  player_name: string;
  dimension: string;
  pos: BlockPos;
  kind: string;
  detail: string;
  observed_at_ms: number;
}

export interface FailureEpisodeDto {
  id: number;
  bot_name: string;
  dimension: string;
  pos: BlockPos;
  action_kind: string;
  target_desc: string;
  reason: string;
  penalty: number;
  occurred_at_ms: number;
}

export interface LearnedMacroDto {
  macro_key: string;
  trigger_context: string;
  sequence_json: string;
  support_count: number;
  updated_at_ms: number;
}

export interface LandmarkDto {
  kind: string;
  label: string;
  dimension: string;
  pos: BlockPos;
  updated_at_ms: number;
}

export interface LearningSnapshotDto {
  total_trails: number;
  active_penalties: number;
  observations: PlayerObservationDto[];
  macros: LearnedMacroDto[];
  failures: FailureEpisodeDto[];
  landmarks: LandmarkDto[];
}

export interface RecipeEntryDto {
  recipe_id: string;
  machine_type: string;
  inputs: [string, number][];
  catalysts: string[];
  outputs: [string, number][];
  byproducts: [string, number][];
  energy_per_tick: number;
  duration_ticks: number;
}

export interface ModpackOverviewDto {
  recipe_count: number;
  catalog_count: number;
  quests_count: number;
  mods: { mod_id: string; count: number }[];
  machines: { machine: string; count: number }[];
  sample_recipes: RecipeEntryDto[];
}

export interface CraftStepDto {
  recipe_id: string;
  machine_type: string;
  output_item: string;
  runs: number;
  produced_qty: number;
  inputs_consumed: [string, number][];
  catalysts_required: string[];
  byproducts: [string, number][];
  energy_cost: number;
  duration_ticks: number;
}

export interface CraftPlanDto {
  target_item: string;
  target_qty: number;
  steps: CraftStepDto[];
  raw_materials_needed: Record<string, number>;
  catalysts_needed: string[];
  leftover_byproducts: Record<string, number>;
  total_energy: number;
  total_ticks: number;
  missing_machines: string[];
}

export interface DashboardSnapshot {
  bots: ConnectedBot[];
  players?: PlayerLiveState[];
  world_env?: WorldEnvState;
  contracts: { id: string; title: string; status: string; assigned_bot: string | null }[];
  chat: ChatFeedEntry[];
  zones: ZoneRecord[];
  storage: StorageEntry[];
  stock_rules: StockRule[];
  recipe_count: number;
  loaded_sections: number;
  autonomy_profile: string;
  ai_config?: AiConfigView;
  lan_worlds?: LanWorldEntry[];
  htn_plans?: HtnPlanDto[];
  pending_approvals?: PendingApprovalDto[];
}

export function botFrameUrl(
  botName: string,
  tick?: number,
  focus?: boolean,
  cameraType?: string,
): string {
  const params = new URLSearchParams();
  if (tick !== undefined) params.set('t', String(tick));
  if (focus) params.set('focus', '1');
  if (cameraType) params.set('camera_type', cameraType);
  const qs = params.toString();
  const base = `/api/bots/${encodeURIComponent(botName)}/frame`;
  return qs ? `${base}?${qs}` : base;
}

export async function fetchStatus(): Promise<DashboardSnapshot> {
  const res = await fetch('/api/status');
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function sendCommand(text: string): Promise<unknown> {
  const res = await fetch('/api/command', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ sender: 'DashboardPlayer', text }),
  });
  return res.json();
}

export async function focusCamera(
  botName: string,
  cameraType = 'FIRST_PERSON',
): Promise<Record<string, unknown>> {
  const res = await fetch('/api/camera/focus', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ bot_name: botName, camera_type: cameraType }),
  });
  return res.json();
}

export async function clearCameraFocus(): Promise<Record<string, unknown>> {
  const res = await fetch('/api/camera/clear', { method: 'POST' });
  return res.json();
}

export async function fetchWorldMap(
  cx?: number,
  cz?: number,
  radius = 30,
  dimension = 'minecraft:overworld',
): Promise<MapCellSample[]> {
  const params = new URLSearchParams({ radius: String(radius), dimension });
  if (cx !== undefined) params.set('cx', String(cx));
  if (cz !== undefined) params.set('cz', String(cz));
  const res = await fetch(`/api/world/map?${params.toString()}`);
  if (!res.ok) return [];
  return res.json();
}

export async function fetchAiConfig(): Promise<AiConfigView> {
  const res = await fetch('/api/ai/config');
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function updateAiConfig(patch: {
  backend?: string;
  base_url?: string;
  model?: string;
  api_key?: string;
  autonomy_enabled?: boolean;
  chatter_mode?: string;
}): Promise<AiConfigView> {
  const res = await fetch('/api/ai/config', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  });
  return res.json();
}

export async function testAiConnection(): Promise<{
  ok: boolean;
  latency_ms: number;
  provider: string;
  speaking_bot: string;
  sample_reply: string;
}> {
  const res = await fetch('/api/ai/test', { method: 'POST' });
  return res.json();
}

export async function resolveApproval(id: string, approved: boolean): Promise<Record<string, unknown>> {
  const res = await fetch(`/api/approvals/${encodeURIComponent(id)}/resolve`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ approved, actor: 'DashboardPlayer' }),
  });
  return res.json();
}

export async function transcribeVoiceBlob(blob: Blob): Promise<{ ok: boolean; transcript: string; engine: string }> {
  const res = await fetch('/api/voice/transcribe', {
    method: 'POST',
    headers: { 'Content-Type': blob.type || 'application/octet-stream' },
    body: blob,
  });
  return res.json();
}

export async function sendBotAction(
  botName: string,
  actionKind: string,
  payload: Record<string, unknown> = {},
  waitMs = 2500,
): Promise<Record<string, unknown>> {
  const res = await fetch(`/api/bots/${encodeURIComponent(botName)}/action`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action_kind: actionKind, payload, wait_ms: waitMs }),
  });
  return res.json();
}

export async function fetchBotState(botName: string): Promise<UniversalBotState> {
  const res = await fetch(`/api/bots/${encodeURIComponent(botName)}/state`);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function spawnProtocolBot(req: {
  bot_name: string;
  role?: string;
  mc_addr: string;
  mc_version?: string;
  access_token?: string;
}): Promise<Record<string, unknown>> {
  const res = await fetch('/api/bots/spawn-protocol', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(req),
  });
  return res.json();
}

export async function disconnectBot(botName: string): Promise<Record<string, unknown>> {
  const res = await fetch(`/api/bots/${encodeURIComponent(botName)}/disconnect`, {
    method: 'POST',
  });
  return res.json();
}

export async function fetchLanWorlds(): Promise<LanWorldEntry[]> {
  const res = await fetch('/api/lan/worlds');
  if (!res.ok) return [];
  return res.json();
}

export async function toggleBotPause(botName: string, paused: boolean): Promise<void> {
  await fetch(`/api/bots/${encodeURIComponent(botName)}/control`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ paused }),
  });
}

export async function updateBotRole(botName: string, profile: BotRoleProfile): Promise<void> {
  await fetch(`/api/bots/${encodeURIComponent(botName)}/role`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(profile),
  });
}

export async function fetchStrategies(item: string, qty = 128): Promise<RankedStrategy[]> {
  const res = await fetch(`/api/strategies?item=${encodeURIComponent(item)}&qty=${qty}`);
  return res.json();
}

export async function addStockRule(rule: StockRule): Promise<void> {
  await fetch('/api/stocks', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(rule),
  });
}

export async function addZone(zone: ZoneRecord): Promise<void> {
  await fetch('/api/zones', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(zone),
  });
}

export async function uploadSchematic(name: string, content: string, origin: BlockPos): Promise<{ step_count: number }> {
  const res = await fetch('/api/schematics/upload', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name, format: 'json', content, origin }),
  });
  return res.json();
}

export async function triggerSync(): Promise<{ uploaded: string[]; downloaded: string[]; conflicts: string[] }> {
  const res = await fetch('/api/sync/trigger', { method: 'POST' });
  return res.json();
}

export async function fetchLearning(): Promise<LearningSnapshotDto> {
  const res = await fetch('/api/learning');
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function fetchModpack(q = ''): Promise<ModpackOverviewDto> {
  const qs = q ? `?q=${encodeURIComponent(q)}` : '';
  const res = await fetch(`/api/modpack${qs}`);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function fetchModpackPlan(item: string, qty = 1): Promise<CraftPlanDto> {
  const res = await fetch(
    `/api/modpack/plan?item=${encodeURIComponent(item)}&qty=${encodeURIComponent(String(qty))}`,
  );
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}
