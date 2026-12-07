use super::tensor::{softmax, DenseLayer};
use serde::{Deserialize, Serialize};

pub const STATE_DIM: usize = 32;
pub const NUM_ACTIONS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(usize)]
pub enum AutonomousAction {
    GatherWood = 0,
    CraftPlanksAndTable = 1,
    CraftWoodPickaxe = 2,
    MineCobblestone = 3,
    CraftStoneTools = 4,
    MineCoalAndIron = 5,
    SmeltOres = 6,
    HarvestNearbyFood = 7,
    OrganizeBaseChest = 8,
    AssistTeammateContract = 9,
    ScoutUnexploredChunk = 10,
    PatrolAndClearHostiles = 11,
}

impl AutonomousAction {
    pub fn from_idx(idx: usize) -> Self {
        match idx {
            0 => Self::GatherWood,
            1 => Self::CraftPlanksAndTable,
            2 => Self::CraftWoodPickaxe,
            3 => Self::MineCobblestone,
            4 => Self::CraftStoneTools,
            5 => Self::MineCoalAndIron,
            6 => Self::SmeltOres,
            7 => Self::HarvestNearbyFood,
            8 => Self::OrganizeBaseChest,
            9 => Self::AssistTeammateContract,
            10 => Self::ScoutUnexploredChunk,
            _ => Self::PatrolAndClearHostiles,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::GatherWood => "GatherWood",
            Self::CraftPlanksAndTable => "CraftPlanksAndTable",
            Self::CraftWoodPickaxe => "CraftWoodPickaxe",
            Self::MineCobblestone => "MineCobblestone",
            Self::CraftStoneTools => "CraftStoneTools",
            Self::MineCoalAndIron => "MineCoalAndIron",
            Self::SmeltOres => "SmeltOres",
            Self::HarvestNearbyFood => "HarvestNearbyFood",
            Self::OrganizeBaseChest => "OrganizeBaseChest",
            Self::AssistTeammateContract => "AssistTeammate",
            Self::ScoutUnexploredChunk => "ScoutFrontier",
            Self::PatrolAndClearHostiles => "PatrolHostiles",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PolicyStateObservation {
    pub health_norm: f32,
    pub food_norm: f32,
    pub free_slots_norm: f32,
    pub logs_norm: f32,
    pub planks_norm: f32,
    pub cobble_norm: f32,
    pub iron_ore_norm: f32,
    pub ingots_norm: f32,
    pub food_items_norm: f32,
    pub tool_tier_norm: f32,
    pub has_table: f32,
    pub near_logs: f32,
    pub near_ores: f32,
    pub near_crops: f32,
    pub near_chest: f32,
    pub near_hostiles: f32,
    pub human_nearby: f32,
    pub teammate_busy: f32,
}

impl PolicyStateObservation {
    pub fn to_vec(&self) -> [f32; STATE_DIM] {
        let mut x = [0.0f32; STATE_DIM];
        x[0] = self.health_norm.clamp(0.0, 1.0);
        x[1] = self.food_norm.clamp(0.0, 1.0);
        x[2] = self.free_slots_norm.clamp(0.0, 1.0);
        x[3] = self.logs_norm.clamp(0.0, 1.0);
        x[4] = self.planks_norm.clamp(0.0, 1.0);
        x[5] = self.cobble_norm.clamp(0.0, 1.0);
        x[6] = self.iron_ore_norm.clamp(0.0, 1.0);
        x[7] = self.ingots_norm.clamp(0.0, 1.0);
        x[8] = self.food_items_norm.clamp(0.0, 1.0);
        x[9] = self.tool_tier_norm.clamp(0.0, 1.0);
        x[10] = self.has_table.clamp(0.0, 1.0);
        x[11] = self.near_logs.clamp(0.0, 1.0);
        x[12] = self.near_ores.clamp(0.0, 1.0);
        x[13] = self.near_crops.clamp(0.0, 1.0);
        x[14] = self.near_chest.clamp(0.0, 1.0);
        x[15] = self.near_hostiles.clamp(0.0, 1.0);
        x[16] = self.human_nearby.clamp(0.0, 1.0);
        x[17] = self.teammate_busy.clamp(0.0, 1.0);
        x[18] = if self.tool_tier_norm < 0.05 { 1.0 } else { 0.0 };
        x[19] = if self.logs_norm >= 0.05 && self.planks_norm < 0.05 { 1.0 } else { 0.0 };
        x[20] = if self.planks_norm >= 0.1 && self.tool_tier_norm < 0.1 { 1.0 } else { 0.0 };
        x[21] = if self.tool_tier_norm >= 0.1 && self.cobble_norm < 0.25 { 1.0 } else { 0.0 };
        x[22] = if self.cobble_norm >= 0.2 && self.tool_tier_norm < 0.4 { 1.0 } else { 0.0 };
        x[23] = if self.tool_tier_norm >= 0.35 && self.iron_ore_norm < 0.3 { 1.0 } else { 0.0 };
        x[24] = if self.iron_ore_norm >= 0.15 { 1.0 } else { 0.0 };
        x[25] = if self.free_slots_norm < 0.12 && self.near_chest > 0.5 { 1.0 } else { 0.0 };
        x[26] = if self.food_norm < 0.65 && self.near_crops > 0.5 { 1.0 } else { 0.0 };
        x[27] = 1.0; // bias feature
        x
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyNet {
    pub shared1: DenseLayer,
    pub shared2: DenseLayer,
    pub policy_head: DenseLayer,
    pub value_head: DenseLayer,
    pub td_loss_ema: f32,
    pub reward_ema: f32,
    pub updates: u64,
}

impl PolicyNet {
    pub fn new_pretrained() -> Self {
        let mut net = Self {
            shared1: DenseLayer::new(STATE_DIM, 64, 0xAAAA_BBBB_CCCC_DDDD),
            shared2: DenseLayer::new(64, 64, 0xBBBB_CCCC_DDDD_EEEE),
            policy_head: DenseLayer::new(64, NUM_ACTIONS, 0xCCCC_DDDD_EEEE_FFFF),
            value_head: DenseLayer::new(64, 1, 0xDDDD_EEEE_FFFF_1111),
            td_loss_ema: 0.25,
            reward_ema: 0.5,
            updates: 0,
        };
        net.bootstrap_survival_priors();
        net
    }

    pub fn forward(&self, state: &[f32; STATE_DIM]) -> (Vec<f32>, f32) {
        let h1 = self.shared1.forward_relu(state);
        let h2 = self.shared2.forward_relu(&h1);
        let logits = self.policy_head.forward_linear(&h2);
        let probs = softmax(&logits);
        let value = self.value_head.forward_linear(&h2)[0];
        (probs, value)
    }

    pub fn select_best_action(&self, obs: &PolicyStateObservation) -> (AutonomousAction, f32, Vec<f32>, f32) {
        let state = obs.to_vec();
        let (probs, value) = self.forward(&state);
        let mut best_i = 0usize;
        let mut best_p = -1.0f32;
        for (i, &p) in probs.iter().enumerate() {
            if p > best_p {
                best_p = p;
                best_i = i;
            }
        }
        (AutonomousAction::from_idx(best_i), value, probs, best_p.max(0.0))
    }

    pub fn td_update(
        &mut self,
        state: &[f32; STATE_DIM],
        action_idx: usize,
        reward: f32,
        next_state: Option<&[f32; STATE_DIM]>,
        lr: f32,
    ) {
        let h1 = self.shared1.forward_relu(state);
        let h2 = self.shared2.forward_relu(&h1);
        let logits = self.policy_head.forward_linear(&h2);
        let probs = softmax(&logits);
        let v_curr = self.value_head.forward_linear(&h2)[0];
        let v_next = next_state.map(|ns| self.forward(ns).1).unwrap_or(0.0);
        let td_target = reward + 0.90 * v_next;
        let advantage = (td_target - v_curr).clamp(-3.0, 3.0);

        // Policy gradient weighted by advantage: dL/dlogits = (probs - one_hot(a)) * (-advantage)
        let mut grad_logits = probs;
        grad_logits[action_idx.min(NUM_ACTIONS - 1)] -= 1.0;
        for g in &mut grad_logits {
            *g *= advantage.clamp(-1.5, 1.5);
        }
        let grad_val = [-(td_target - v_curr).clamp(-2.0, 2.0)];

        let gh2_p = self.policy_head.backward_linear(&h2, &grad_logits, lr * 0.5);
        let gh2_v = self.value_head.backward_linear(&h2, &grad_val, lr);
        let mut gh2 = vec![0.0f32; 64];
        for i in 0..64 {
            gh2[i] = gh2_p[i] + gh2_v[i];
        }
        let gh1 = self.shared2.backward_relu(&h1, &h2, &gh2, lr * 0.5);
        let _ = self.shared1.backward_relu(state, &h1, &gh1, lr * 0.5);

        self.updates += 1;
        self.td_loss_ema = self.td_loss_ema * 0.95 + (advantage * advantage) * 0.05;
        self.reward_ema = self.reward_ema * 0.95 + reward * 0.05;
    }

    fn supervise_pair(&mut self, obs: &PolicyStateObservation, action: AutonomousAction, lr: f32) {
        let x = obs.to_vec();
        let h1 = self.shared1.forward_relu(&x);
        let h2 = self.shared2.forward_relu(&h1);
        let logits = self.policy_head.forward_linear(&h2);
        let mut grad_logits = softmax(&logits);
        grad_logits[action as usize] -= 1.0;
        let gh2 = self.policy_head.backward_linear(&h2, &grad_logits, lr);
        let gh1 = self.shared2.backward_relu(&h1, &h2, &gh2, lr);
        let _ = self.shared1.backward_relu(&x, &h1, &gh1, lr);
    }

    fn bootstrap_survival_priors(&mut self) {
        let mut examples: Vec<(PolicyStateObservation, AutonomousAction)> = Vec::new();
        let mut fresh = PolicyStateObservation { health_norm: 1.0, food_norm: 1.0, free_slots_norm: 1.0, near_logs: 1.0, ..Default::default() };
        examples.push((fresh.clone(), AutonomousAction::GatherWood));

        fresh.near_logs = 0.0;
        examples.push((fresh.clone(), AutonomousAction::ScoutUnexploredChunk));

        let with_logs = PolicyStateObservation { health_norm: 1.0, food_norm: 1.0, free_slots_norm: 0.95, logs_norm: 0.3, near_logs: 1.0, ..Default::default() };
        examples.push((with_logs, AutonomousAction::CraftPlanksAndTable));

        let with_planks = PolicyStateObservation { health_norm: 1.0, food_norm: 1.0, free_slots_norm: 0.9, logs_norm: 0.2, planks_norm: 0.3, has_table: 1.0, ..Default::default() };
        examples.push((with_planks, AutonomousAction::CraftWoodPickaxe));

        let with_wood_pick = PolicyStateObservation { health_norm: 1.0, food_norm: 1.0, free_slots_norm: 0.85, tool_tier_norm: 0.25, near_ores: 0.5, ..Default::default() };
        examples.push((with_wood_pick, AutonomousAction::MineCobblestone));

        let with_cobble = PolicyStateObservation { health_norm: 1.0, food_norm: 1.0, free_slots_norm: 0.8, cobble_norm: 0.4, tool_tier_norm: 0.25, has_table: 1.0, ..Default::default() };
        examples.push((with_cobble, AutonomousAction::CraftStoneTools));

        let ready_for_iron = PolicyStateObservation { health_norm: 1.0, food_norm: 1.0, free_slots_norm: 0.75, cobble_norm: 0.3, tool_tier_norm: 0.5, near_ores: 1.0, ..Default::default() };
        examples.push((ready_for_iron, AutonomousAction::MineCoalAndIron));

        let ready_smelt = PolicyStateObservation { health_norm: 1.0, food_norm: 1.0, free_slots_norm: 0.7, iron_ore_norm: 0.35, tool_tier_norm: 0.5, ..Default::default() };
        examples.push((ready_smelt, AutonomousAction::SmeltOres));

        let hungry = PolicyStateObservation { health_norm: 0.9, food_norm: 0.4, free_slots_norm: 0.7, near_crops: 1.0, ..Default::default() };
        examples.push((hungry, AutonomousAction::HarvestNearbyFood));

        let full_inv = PolicyStateObservation { health_norm: 1.0, food_norm: 0.9, free_slots_norm: 0.05, near_chest: 1.0, ..Default::default() };
        examples.push((full_inv, AutonomousAction::OrganizeBaseChest));

        let collab = PolicyStateObservation { health_norm: 1.0, food_norm: 0.9, free_slots_norm: 0.8, teammate_busy: 1.0, human_nearby: 1.0, ..Default::default() };
        examples.push((collab, AutonomousAction::AssistTeammateContract));

        let defense = PolicyStateObservation { health_norm: 0.85, food_norm: 0.9, free_slots_norm: 0.8, near_hostiles: 1.0, tool_tier_norm: 0.5, ..Default::default() };
        examples.push((defense, AutonomousAction::PatrolAndClearHostiles));

        for _ in 0..35 {
            for (obs, act) in &examples {
                self.supervise_pair(obs, *act, 0.06);
            }
        }
    }
}
