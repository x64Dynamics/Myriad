import type { BlockPos } from './types';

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

export interface NeuralActionProbDto {
  action: string;
  probability: number;
}

export interface NeuralDecisionDto {
  bot_name: string;
  action: string;
  confidence: number;
  value_estimate: number;
  timestamp_ms: number;
}

export interface NeuralSnapshotDto {
  intent_architecture: string;
  intent_updates: number;
  intent_loss_ema: number;
  intent_accuracy: number;
  policy_architecture: string;
  policy_updates: number;
  policy_td_loss_ema: number;
  policy_reward_ema: number;
  latest_action_probs: NeuralActionProbDto[];
  recent_decisions: NeuralDecisionDto[];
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
