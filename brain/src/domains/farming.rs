use myriad_wire::BlockPos;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CropPlotCell {
    pub pos: BlockPos,
    pub crop_id: String,
    pub growth_age: u8,
    pub max_age: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FarmActionPlan {
    pub harvest_and_replant: Vec<BlockPos>,
    pub seed_needed: usize,
    pub breed_pairs: usize,
    pub cramming_blocked: bool,
}

pub fn plan_farm_cycle(
    plots: &[CropPlotCell],
    nearby_animals: usize,
    breed_food_available: usize,
) -> FarmActionPlan {
    let harvest_and_replant: Vec<BlockPos> = plots
        .iter()
        .filter(|c| c.growth_age >= c.max_age)
        .map(|c| c.pos)
        .collect();
    let seed_needed = harvest_and_replant.len();

    // Respect Minecraft default entity cramming cap of 24
    let cramming_blocked = nearby_animals >= 24;
    let breed_pairs = if cramming_blocked {
        0
    } else {
        (breed_food_available / 2).min((24 - nearby_animals) / 2)
    };

    FarmActionPlan {
        harvest_and_replant,
        seed_needed,
        breed_pairs,
        cramming_blocked,
    }
}
