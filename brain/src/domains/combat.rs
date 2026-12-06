use myriad_wire::{BlockPos, EntityObservation, Vec3d};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatDecision {
    UseTotemOrEat,
    RaiseShield,
    MeleeStrike(u64),
    RangedKite(u64),
    RetreatToSafety,
    Clear,
}

pub fn decide_combat_action(
    bot_pos: Vec3d,
    health: f32,
    has_shield: bool,
    has_ranged: bool,
    entities: &[EntityObservation],
) -> CombatDecision {
    if health <= 6.0 {
        return CombatDecision::UseTotemOrEat;
    }
    let nearest_hostile = entities
        .iter()
        .filter(|e| e.hostile)
        .min_by(|a, b| {
            a.pos
                .distance(bot_pos)
                .partial_cmp(&b.pos.distance(bot_pos))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    let Some(target) = nearest_hostile else {
        return CombatDecision::Clear;
    };
    let dist = target.pos.distance(bot_pos);
    if target.kind.contains("creeper") && dist < 4.5 {
        return if has_shield {
            CombatDecision::RaiseShield
        } else {
            CombatDecision::RetreatToSafety
        };
    }
    if dist <= 3.6 {
        CombatDecision::MeleeStrike(target.entity_id)
    } else if has_ranged && dist <= 18.0 {
        CombatDecision::RangedKite(target.entity_id)
    } else if has_shield && target.kind.contains("skeleton") {
        CombatDecision::RaiseShield
    } else {
        CombatDecision::MeleeStrike(target.entity_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VillagerOffer {
    pub book_enchantment: String,
    pub level: u16,
    pub emerald_cost: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VillagerRollTarget {
    pub enchantment: String,
    pub min_level: u16,
    pub max_emeralds: u32,
}

pub fn offer_matches_target(offers: &[VillagerOffer], target: &VillagerRollTarget) -> bool {
    offers.iter().any(|o| {
        o.book_enchantment == target.enchantment
            && o.level >= target.min_level
            && o.emerald_cost <= target.max_emeralds
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RescuePlan {
    pub fallen_bot: String,
    pub dimension: String,
    pub death_pos: BlockPos,
    pub ticks_remaining_before_despawn: i64,
    pub urgent: bool,
}

pub fn plan_teammate_rescue(
    fallen_bot: &str,
    dimension: &str,
    death_pos: BlockPos,
    died_at_ms: u64,
    now_ms: u64,
) -> RescuePlan {
    let elapsed_ticks = (now_ms.saturating_sub(died_at_ms) / 50) as i64;
    let remaining = 6000 - elapsed_ticks;
    RescuePlan {
        fallen_bot: fallen_bot.to_string(),
        dimension: dimension.to_string(),
        death_pos,
        ticks_remaining_before_despawn: remaining,
        urgent: remaining > 0 && remaining <= 6000,
    }
}
