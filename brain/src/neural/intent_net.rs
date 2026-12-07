use super::tensor::{softmax, DenseLayer};
use serde::{Deserialize, Serialize};

pub const INTENT_DIM: usize = 256;
pub const NUM_INTENT_CLASSES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(usize)]
pub enum NeuralIntentClass {
    Stop = 0,
    Help = 1,
    ComeHere = 2,
    Follow = 3,
    GatherWoodOrPlant = 4,
    MineOreOrStone = 5,
    CraftItem = 6,
    BringItems = 7,
    SortStorage = 8,
    HarvestFarm = 9,
    BuildSchematic = 10,
    DiagnoseRedstone = 11,
    BalanceFactory = 12,
    RollVillager = 13,
    RescueTeammate = 14,
    GuardPlayer = 15,
    ClearArea = 16,
    ExploreArea = 17,
    DropItems = 18,
    StatusReport = 19,
}

impl NeuralIntentClass {
    pub fn from_idx(idx: usize) -> Self {
        match idx {
            0 => Self::Stop,
            1 => Self::Help,
            2 => Self::ComeHere,
            3 => Self::Follow,
            4 => Self::GatherWoodOrPlant,
            5 => Self::MineOreOrStone,
            6 => Self::CraftItem,
            7 => Self::BringItems,
            8 => Self::SortStorage,
            9 => Self::HarvestFarm,
            10 => Self::BuildSchematic,
            11 => Self::DiagnoseRedstone,
            12 => Self::BalanceFactory,
            13 => Self::RollVillager,
            14 => Self::RescueTeammate,
            15 => Self::GuardPlayer,
            16 => Self::ClearArea,
            17 => Self::ExploreArea,
            18 => Self::DropItems,
            _ => Self::StatusReport,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Stop => "Stop",
            Self::Help => "Help",
            Self::ComeHere => "ComeHere",
            Self::Follow => "Follow",
            Self::GatherWoodOrPlant => "GatherResource",
            Self::MineOreOrStone => "MineResource",
            Self::CraftItem => "CraftItem",
            Self::BringItems => "BringItems",
            Self::SortStorage => "SortStorage",
            Self::HarvestFarm => "HarvestFarm",
            Self::BuildSchematic => "BuildSchematic",
            Self::DiagnoseRedstone => "DiagnoseRedstone",
            Self::BalanceFactory => "BalanceFactory",
            Self::RollVillager => "RollVillager",
            Self::RescueTeammate => "RescueTeammate",
            Self::GuardPlayer => "GuardPlayer",
            Self::ClearArea => "ClearArea",
            Self::ExploreArea => "ExploreArea",
            Self::DropItems => "DropItems",
            Self::StatusReport => "StatusReport",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntentNet {
    pub layer1: DenseLayer,
    pub layer2: DenseLayer,
    pub head: DenseLayer,
    pub loss_ema: f32,
    pub train_accuracy: f32,
    pub updates: u64,
}

impl IntentNet {
    pub fn new_untrained() -> Self {
        Self {
            layer1: DenseLayer::new(INTENT_DIM, 96, 0x1122_3344_5566_7788),
            layer2: DenseLayer::new(96, 48, 0x2233_4455_6677_8899),
            head: DenseLayer::new(48, NUM_INTENT_CLASSES, 0x3344_5566_7788_99AA),
            loss_ema: 2.9,
            train_accuracy: 0.05,
            updates: 0,
        }
    }

    pub fn new_pretrained() -> Self {
        let mut net = Self::new_untrained();
        net.pretrain_curriculum();
        net
    }

    pub fn featurize_text(text: &str) -> [f32; INTENT_DIM] {
        let mut vec = [0.0f32; INTENT_DIM];
        let lower = text.trim().to_ascii_lowercase();
        let cleaned: String = lower
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == ' ' { c } else { ' ' })
            .collect();
        let tokens: Vec<&str> = cleaned.split_whitespace().collect();
        for tok in &tokens {
            hash_add(&mut vec, tok.as_bytes(), 2.0);
        }
        for pair in tokens.windows(2) {
            let bi = format!("{}_{}", pair[0], pair[1]);
            hash_add(&mut vec, bi.as_bytes(), 2.5);
        }
        let bytes = cleaned.as_bytes();
        for win in bytes.windows(3) {
            hash_add(&mut vec, win, 1.0);
        }
        let norm_sq: f32 = vec.iter().map(|v| v * v).sum();
        if norm_sq > 1e-6 {
            let inv = norm_sq.sqrt().recip();
            for v in &mut vec {
                *v *= inv;
            }
        }
        vec
    }

    pub fn predict(&self, text: &str) -> (NeuralIntentClass, f32, Vec<f32>) {
        let x = Self::featurize_text(text);
        let h1 = self.layer1.forward_relu(&x);
        let h2 = self.layer2.forward_relu(&h1);
        let logits = self.head.forward_linear(&h2);
        let probs = softmax(&logits);
        let mut best_i = 0usize;
        let mut best_p = -1.0f32;
        for (i, &p) in probs.iter().enumerate() {
            if p > best_p {
                best_p = p;
                best_i = i;
            }
        }
        (NeuralIntentClass::from_idx(best_i), best_p.max(0.0), probs)
    }

    pub fn train_step(&mut self, text: &str, target: NeuralIntentClass, lr: f32) -> (f32, bool) {
        let x = Self::featurize_text(text);
        let h1 = self.layer1.forward_relu(&x);
        let h2 = self.layer2.forward_relu(&h1);
        let logits = self.head.forward_linear(&h2);
        let probs = softmax(&logits);
        let t_idx = target as usize;
        let pred_idx = probs
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0);
        let loss = -probs[t_idx].max(1e-6).ln();

        let mut grad_logits = probs;
        grad_logits[t_idx] -= 1.0;

        let grad_h2 = self.head.backward_linear(&h2, &grad_logits, lr);
        let grad_h1 = self.layer2.backward_relu(&h1, &h2, &grad_h2, lr);
        let _ = self.layer1.backward_relu(&x, &h1, &grad_h1, lr);

        self.updates += 1;
        self.loss_ema = self.loss_ema * 0.96 + loss * 0.04;
        let correct = pred_idx == t_idx;
        let acc_sample = if correct { 1.0 } else { 0.0 };
        self.train_accuracy = self.train_accuracy * 0.98 + acc_sample * 0.02;
        (loss, correct)
    }

    pub fn pretrain_curriculum(&mut self) {
        let samples = curriculum_samples();
        let epochs = 45usize;
        let mut last_correct = 0usize;
        for epoch in 0..epochs {
            let mut epoch_correct = 0usize;
            for (idx, (phrase, _cls)) in samples.iter().enumerate() {
                let shift_idx = (idx * 7 + epoch * 13) % samples.len();
                let _ = phrase;
                let (p, c) = samples[shift_idx];
                let (_, ok) = self.train_step(p, c, 0.06);
                if ok {
                    epoch_correct += 1;
                }
            }
            last_correct = epoch_correct;
        }
        self.train_accuracy = (last_correct as f32 / samples.len() as f32).clamp(0.0, 1.0);
    }
}

fn hash_add(vec: &mut [f32; INTENT_DIM], data: &[u8], weight: f32) {
    let mut h = 2166136261u32;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    let idx = (h as usize) % INTENT_DIM;
    let sign = if (h >> 31) == 0 { 1.0 } else { -1.0 };
    vec[idx] += sign * weight;
}

fn curriculum_samples() -> Vec<(&'static str, NeuralIntentClass)> {
    use NeuralIntentClass::*;
    vec![
        ("stop", Stop), ("halt", Stop), ("cancel task", Stop), ("stand down", Stop), ("stop moving", Stop),
        ("freeze right there", Stop), ("nevermind stop", Stop), ("wait right here", Stop),
        ("help", Help), ("help me", Help), ("what can you do", Help), ("show commands", Help), ("need assistance", Help),
        ("come here", ComeHere), ("come to me", ComeHere), ("get over here", ComeHere), ("over here", ComeHere),
        ("fly to me", ComeHere), ("come over here please", ComeHere), ("head over to me", ComeHere),
        ("follow me", Follow), ("follow", Follow), ("stick with me", Follow), ("stay beside me", Follow), ("walk with me", Follow),
        ("chop oak logs", GatherWoodOrPlant), ("gather wood", GatherWoodOrPlant), ("chop some trees", GatherWoodOrPlant),
        ("get 16 logs", GatherWoodOrPlant), ("collect oak wood", GatherWoodOrPlant), ("cut down birch tree", GatherWoodOrPlant),
        ("mine iron ore", MineOreOrStone), ("mine diamonds", MineOreOrStone), ("dig cobblestone", MineOreOrStone),
        ("mine 8 coal", MineOreOrStone), ("mine copper and gold ore", MineOreOrStone), ("quarry to y 12", MineOreOrStone),
        ("craft a wooden pickaxe", CraftItem), ("make me a crafting table", CraftItem), ("craft torches", CraftItem),
        ("smelt iron ingots", CraftItem), ("craft lv circuits", CraftItem), ("make a furnace and stone pickaxe", CraftItem),
        ("bring me iron ingots", BringItems), ("fetch 16 torches for me", BringItems), ("bring wood to me", BringItems),
        ("sort the chests", SortStorage), ("organize base storage", SortStorage), ("tidy storage chest", SortStorage),
        ("harvest the wheat farm", HarvestFarm), ("replant crops and potatoes", HarvestFarm), ("collect mature wheat", HarvestFarm),
        ("build starter house schematic", BuildSchematic), ("build wall here", BuildSchematic), ("construct shelter", BuildSchematic),
        ("diagnose redstone", DiagnoseRedstone), ("fix broken repeater sorter", DiagnoseRedstone), ("check clogged hopper", DiagnoseRedstone),
        ("balance the factory machines", BalanceFactory), ("distribute coal across furnaces", BalanceFactory),
        ("roll villager for mending", RollVillager), ("cycle lectern for efficiency", RollVillager),
        ("rescue kingo", RescueTeammate), ("save our teammate drops", RescueTeammate),
        ("guard me", GuardPlayer), ("protect me from zombies", GuardPlayer), ("watch my back", GuardPlayer),
        ("clear this area", ClearArea), ("flatten 8x8 area", ClearArea), ("excavate area", ClearArea),
        ("explore north", ExploreArea), ("scout the surrounding area", ExploreArea), ("explore frontier caves", ExploreArea),
        ("drop cobblestone", DropItems), ("toss me your wood", DropItems), ("give me all iron", DropItems),
        ("status", StatusReport), ("what are you doing", StatusReport), ("where are you now", StatusReport),
    ]
}
