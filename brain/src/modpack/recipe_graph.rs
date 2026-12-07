use myriad_wire::RecipeEntryWire;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CraftStep {
    pub recipe_id: String,
    pub machine_type: String,
    pub output_item: String,
    pub runs: u32,
    pub produced_qty: u32,
    pub inputs_consumed: Vec<(String, u32)>,
    pub catalysts_required: Vec<String>,
    pub byproducts: Vec<(String, u32)>,
    pub energy_cost: u64,
    pub duration_ticks: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CraftPlan {
    pub target_item: String,
    pub target_qty: u32,
    pub steps: Vec<CraftStep>,
    pub raw_materials_needed: HashMap<String, u32>,
    pub catalysts_needed: HashSet<String>,
    pub leftover_byproducts: HashMap<String, u32>,
    pub total_energy: u64,
    pub total_ticks: u64,
    pub missing_machines: Vec<String>,
}

#[derive(Default)]
pub struct RecipeGraph {
    recipes_by_id: HashMap<String, RecipeEntryWire>,
    by_output: HashMap<String, Vec<String>>,
}

impl RecipeGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_batch(&mut self, batch: &[RecipeEntryWire]) {
        for r in batch {
            for (out_id, _) in &r.outputs {
                let entry = self.by_output.entry(out_id.clone()).or_default();
                if !entry.contains(&r.recipe_id) {
                    entry.push(r.recipe_id.clone());
                }
            }
            self.recipes_by_id.insert(r.recipe_id.clone(), r.clone());
        }
    }

    pub fn recipe_count(&self) -> usize {
        self.recipes_by_id.len()
    }

    pub fn recipes_for(&self, item_id: &str) -> Vec<&RecipeEntryWire> {
        self.by_output
            .get(item_id)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| self.recipes_by_id.get(id))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Resolves a full multi-tier crafting plan (GTNH-scale safe) with cycle breaking,
    /// stock consumption, catalyst tracking, and machine tier availability checks.
    pub fn solve_crafting_plan(
        &self,
        goal_item: &str,
        goal_qty: u32,
        initial_stock: &HashMap<String, u32>,
        unlocked_machines: Option<&HashSet<String>>,
    ) -> CraftPlan {
        let mut plan = CraftPlan {
            target_item: goal_item.to_string(),
            target_qty: goal_qty,
            ..Default::default()
        };
        let mut stock = initial_stock.clone();
        let mut active_stack = HashSet::new();
        let mut missing_machines = HashSet::new();

        self.resolve_item(
            goal_item,
            goal_qty,
            &mut stock,
            unlocked_machines,
            &mut active_stack,
            &mut plan,
            &mut missing_machines,
            0,
        );

        plan.missing_machines = missing_machines.into_iter().collect();
        plan
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_item(
        &self,
        item: &str,
        needed: u32,
        stock: &mut HashMap<String, u32>,
        unlocked_machines: Option<&HashSet<String>>,
        active_stack: &mut HashSet<String>,
        plan: &mut CraftPlan,
        missing_machines: &mut HashSet<String>,
        depth: usize,
    ) -> bool {
        if needed == 0 {
            return false;
        }
        // Consume existing stock/byproducts first
        let avail = stock.get(item).copied().unwrap_or(0);
        let used_from_stock = avail.min(needed);
        if used_from_stock > 0 {
            *stock.get_mut(item).unwrap() -= used_from_stock;
        }
        let remaining = needed - used_from_stock;
        if remaining == 0 {
            return false;
        }

        // Cycle protection (e.g., 1 block <-> 9 ingots) & recursion depth limit
        if active_stack.contains(item) {
            return true;
        }
        if depth > 48 {
            *plan.raw_materials_needed.entry(item.to_string()).or_insert(0) += remaining;
            return false;
        }

        // Sort eligible recipes preferring lower input count & duration, and skip ones that cycle back into active_stack
        let mut candidates: Vec<&RecipeEntryWire> = self
            .recipes_for(item)
            .into_iter()
            .filter(|r| {
                unlocked_machines
                    .map(|u| {
                        r.machine_type == "crafting_table"
                            || r.machine_type == "furnace"
                            || u.contains(&r.machine_type)
                    })
                    .unwrap_or(true)
            })
            .collect();

        candidates.sort_by_key(|r| r.inputs.len() * 10 + r.duration_ticks as usize / 20);

        if candidates.is_empty() {
            if let Some(locked) = self.recipes_for(item).first() {
                missing_machines.insert(locked.machine_type.clone());
            }
            *plan.raw_materials_needed.entry(item.to_string()).or_insert(0) += remaining;
            return false;
        }

        let mut any_cycle = false;
        for recipe in candidates {
            let saved_stock = stock.clone();
            let saved_plan = plan.clone();

            let out_per_run = recipe
                .outputs
                .iter()
                .find(|(id, _)| id == item)
                .map(|(_, q)| (*q).max(1))
                .unwrap_or(1);
            let runs = remaining.div_ceil(out_per_run);
            let produced_total = runs * out_per_run;
            let surplus = produced_total - remaining;
            if surplus > 0 {
                *stock.entry(item.to_string()).or_insert(0) += surplus;
            }

            active_stack.insert(item.to_string());
            let mut consumed = Vec::with_capacity(recipe.inputs.len());
            let mut hit_cycle = false;
            for (in_id, in_qty) in &recipe.inputs {
                let total_in = (*in_qty) * runs;
                consumed.push((in_id.clone(), total_in));
                if self.resolve_item(
                    in_id,
                    total_in,
                    stock,
                    unlocked_machines,
                    active_stack,
                    plan,
                    missing_machines,
                    depth + 1,
                ) {
                    hit_cycle = true;
                    break;
                }
            }
            active_stack.remove(item);

            if hit_cycle {
                any_cycle = true;
                *stock = saved_stock;
                *plan = saved_plan;
                continue;
            }

            for cat in &recipe.catalysts {
                plan.catalysts_needed.insert(cat.clone());
            }
            for (bp_id, bp_qty) in &recipe.byproducts {
                let total_bp = (*bp_qty) * runs;
                *stock.entry(bp_id.clone()).or_insert(0) += total_bp;
                *plan.leftover_byproducts.entry(bp_id.clone()).or_insert(0) += total_bp;
            }

            let step_energy =
                (recipe.energy_per_tick as u64) * (recipe.duration_ticks as u64) * (runs as u64);
            let step_ticks = (recipe.duration_ticks as u64) * (runs as u64);
            plan.total_energy += step_energy;
            plan.total_ticks += step_ticks;
            plan.steps.push(CraftStep {
                recipe_id: recipe.recipe_id.clone(),
                machine_type: recipe.machine_type.clone(),
                output_item: item.to_string(),
                runs,
                produced_qty: produced_total,
                inputs_consumed: consumed,
                catalysts_required: recipe.catalysts.clone(),
                byproducts: recipe
                    .byproducts
                    .iter()
                    .map(|(id, q)| (id.clone(), (*q) * runs))
                    .collect(),
                energy_cost: step_energy,
                duration_ticks: step_ticks,
            });
            return false;
        }

        if any_cycle && depth > 0 {
            return true;
        }
        // Treat truly uncraftable / pure-cycle root as raw material
        *plan.raw_materials_needed.entry(item.to_string()).or_insert(0) += remaining;
        false
    }

    pub fn mod_breakdown(&self) -> Vec<(String, usize)> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for r in self.recipes_by_id.values() {
            let ns = r
                .outputs
                .first()
                .and_then(|(id, _)| id.split(':').next())
                .unwrap_or("minecraft")
                .to_string();
            *counts.entry(ns).or_insert(0) += 1;
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }

    pub fn machine_breakdown(&self) -> Vec<(String, usize)> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for r in self.recipes_by_id.values() {
            *counts.entry(r.machine_type.clone()).or_insert(0) += 1;
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }

    pub fn sample_recipes(&self, query: Option<&str>, limit: usize) -> Vec<RecipeEntryWire> {
        let q = query.unwrap_or("").trim().to_ascii_lowercase();
        let mut list: Vec<RecipeEntryWire> = self
            .recipes_by_id
            .values()
            .filter(|r| {
                if q.is_empty() {
                    return true;
                }
                r.recipe_id.to_ascii_lowercase().contains(&q)
                    || r.machine_type.to_ascii_lowercase().contains(&q)
                    || r.outputs.iter().any(|(id, _)| id.to_ascii_lowercase().contains(&q))
                    || r.inputs.iter().any(|(id, _)| id.to_ascii_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        list.sort_by(|a, b| a.recipe_id.cmp(&b.recipe_id));
        list.truncate(limit);
        list
    }
}
