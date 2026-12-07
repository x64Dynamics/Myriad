pub mod intent_net;
pub mod policy_net;
pub mod tensor;

use crate::memory::MemoryStore;
use dashmap::DashMap;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub use intent_net::{IntentNet, NeuralIntentClass, INTENT_DIM, NUM_INTENT_CLASSES};
pub use policy_net::{
    AutonomousAction, PolicyNet, PolicyStateObservation, NUM_ACTIONS, STATE_DIM,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralDecisionRecord {
    pub bot_name: String,
    pub action: String,
    pub confidence: f32,
    pub value_estimate: f32,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralActionProbView {
    pub action: String,
    pub probability: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralSnapshot {
    pub intent_architecture: String,
    pub intent_updates: u64,
    pub intent_loss_ema: f32,
    pub intent_accuracy: f32,
    pub policy_architecture: String,
    pub policy_updates: u64,
    pub policy_td_loss_ema: f32,
    pub policy_reward_ema: f32,
    pub latest_action_probs: Vec<NeuralActionProbView>,
    pub recent_decisions: Vec<NeuralDecisionRecord>,
}

struct PendingTransition {
    state_vec: [f32; STATE_DIM],
    action_idx: usize,
}

pub struct NeuralEngine {
    pub intent_net: RwLock<IntentNet>,
    pub policy_net: RwLock<PolicyNet>,
    pending_transitions: DashMap<String, PendingTransition>,
    latest_probs: RwLock<Vec<f32>>,
    recent_decisions: RwLock<VecDeque<NeuralDecisionRecord>>,
}

impl NeuralEngine {
    pub fn new_or_load(memory: &MemoryStore) -> Self {
        let intent_net = memory
            .load_neural_weights("intent_net")
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<IntentNet>(&json).ok())
            .unwrap_or_else(IntentNet::new_pretrained);

        let policy_net = memory
            .load_neural_weights("policy_net")
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<PolicyNet>(&json).ok())
            .unwrap_or_else(PolicyNet::new_pretrained);

        Self {
            intent_net: RwLock::new(intent_net),
            policy_net: RwLock::new(policy_net),
            pending_transitions: DashMap::new(),
            latest_probs: RwLock::new(vec![1.0 / NUM_ACTIONS as f32; NUM_ACTIONS]),
            recent_decisions: RwLock::new(VecDeque::with_capacity(32)),
        }
    }

    pub fn classify_chat(&self, text: &str) -> (NeuralIntentClass, f32) {
        let net = self.intent_net.read();
        let (cls, conf, _) = net.predict(text);
        (cls, conf)
    }

    pub fn reinforce_intent(&self, text: &str, class_idx: NeuralIntentClass, memory: &MemoryStore, now_ms: u64) {
        let updates = {
            let mut net = self.intent_net.write();
            net.train_step(text, class_idx, 0.03);
            net.updates
        };
        if updates % 8 == 0 {
            if let Ok(json) = serde_json::to_string(&*self.intent_net.read()) {
                let _ = memory.save_neural_weights("intent_net", &json, now_ms);
            }
        }
    }

    pub fn choose_autonomous_action(
        &self,
        bot_name: &str,
        obs: &PolicyStateObservation,
        now_ms: u64,
    ) -> (AutonomousAction, f32) {
        let (action, value, probs, conf) = self.policy_net.read().select_best_action(obs);
        *self.latest_probs.write() = probs;
        self.pending_transitions.insert(
            bot_name.to_string(),
            PendingTransition {
                state_vec: obs.to_vec(),
                action_idx: action as usize,
            },
        );
        let mut hist = self.recent_decisions.write();
        if hist.len() >= 24 {
            hist.pop_front();
        }
        hist.push_back(NeuralDecisionRecord {
            bot_name: bot_name.to_string(),
            action: action.name().to_string(),
            confidence: conf,
            value_estimate: value,
            timestamp_ms: now_ms,
        });
        (action, conf)
    }

    pub fn record_outcome_reward(
        &self,
        bot_name: &str,
        reward: f32,
        next_obs: Option<&PolicyStateObservation>,
        memory: &MemoryStore,
        now_ms: u64,
    ) {
        let Some((_, tr)) = self.pending_transitions.remove(bot_name) else {
            return;
        };
        let next_vec = next_obs.map(|o| o.to_vec());
        let updates = {
            let mut net = self.policy_net.write();
            net.td_update(&tr.state_vec, tr.action_idx, reward, next_vec.as_ref(), 0.02);
            net.updates
        };
        if updates % 4 == 0 {
            if let Ok(json) = serde_json::to_string(&*self.policy_net.read()) {
                let _ = memory.save_neural_weights("policy_net", &json, now_ms);
            }
        }
    }

    pub fn snapshot(&self) -> NeuralSnapshot {
        let intent = self.intent_net.read();
        let policy = self.policy_net.read();
        let probs = self.latest_probs.read();
        let latest_action_probs = (0..NUM_ACTIONS)
            .map(|i| NeuralActionProbView {
                action: AutonomousAction::from_idx(i).name().to_string(),
                probability: probs.get(i).copied().unwrap_or(0.0),
            })
            .collect();
        NeuralSnapshot {
            intent_architecture: format!("MLP {INTENT_DIM}->96->48->{NUM_INTENT_CLASSES}"),
            intent_updates: intent.updates,
            intent_loss_ema: intent.loss_ema,
            intent_accuracy: intent.train_accuracy,
            policy_architecture: format!("Actor-Critic {STATE_DIM}->64->64->{NUM_ACTIONS}+V"),
            policy_updates: policy.updates,
            policy_td_loss_ema: policy.td_loss_ema,
            policy_reward_ema: policy.reward_ema,
            latest_action_probs,
            recent_decisions: self.recent_decisions.read().iter().cloned().rev().take(12).collect(),
        }
    }
}
