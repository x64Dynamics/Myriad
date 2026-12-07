export * from './types';
import type {
  AiConfigView,
  BlockPos,
  BotRoleProfile,
  CraftPlanDto,
  DashboardSnapshot,
  LanWorldEntry,
  LearningSnapshotDto,
  MapCellSample,
  ModpackOverviewDto,
  NeuralSnapshotDto,
  RankedStrategy,
  StockRule,
  UniversalBotState,
  ZoneRecord,
} from './types';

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

export async function joinAutonomousPlayer(req: {
  bot_name: string;
  role?: string;
  mc_addr?: string;
  mc_version?: string;
  access_token?: string;
}): Promise<Record<string, unknown>> {
  const res = await fetch('/api/bots/join', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(req),
  });
  return res.json();
}

export async function spawnProtocolBot(req: {
  bot_name: string;
  role?: string;
  mc_addr: string;
  mc_version?: string;
  access_token?: string;
}): Promise<Record<string, unknown>> {
  return joinAutonomousPlayer(req);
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

export async function fetchNeural(): Promise<NeuralSnapshotDto> {
  const res = await fetch('/api/neural');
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
