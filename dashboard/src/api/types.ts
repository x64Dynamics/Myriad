export * from './domain_types';
import type { HtnPlanDto, PendingApprovalDto } from './domain_types';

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

export function formatBodyKind(kind: string): string {
  if (kind === 'HumanClient') return 'Human Player';
  if (kind === 'ServerPlugin') return 'Coordinator';
  if (kind === 'HeadlessModdedClient') return 'Modded Client';
  return 'Autonomous Client';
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
