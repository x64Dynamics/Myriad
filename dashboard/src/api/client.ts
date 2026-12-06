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

export interface DashboardSnapshot {
  bots: ConnectedBot[];
  contracts: { id: string; title: string; status: string; assigned_bot: string | null }[];
  chat: ChatFeedEntry[];
  zones: ZoneRecord[];
  storage: StorageEntry[];
  stock_rules: StockRule[];
  recipe_count: number;
  loaded_sections: number;
  autonomy_profile: string;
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
