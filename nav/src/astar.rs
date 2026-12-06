use crate::cost::NavCapabilities;
use crate::goals::Goal;
use crate::movements::{generate_neighbors, MovementEdge};
use crate::world_cache::VoxelWorldCache;
use myriad_wire::{BlockPos, MovementKindWire, WaypointNode};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

#[derive(Debug, Clone)]
pub struct NavPlanConfig {
    pub max_nodes: usize,
    pub heuristic_weight: f32,
}

impl Default for NavPlanConfig {
    fn default() -> Self {
        Self {
            max_nodes: 25_000,
            heuristic_weight: 1.05,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NavPlanResult {
    pub start_dim: String,
    pub start_pos: BlockPos,
    pub reached_goal: bool,
    pub expanded_nodes: usize,
    pub total_cost: f32,
    pub steps: Vec<MovementEdge>,
    pub waypoints: Vec<WaypointNode>,
}

#[derive(Clone)]
struct HeapItem {
    f_score: f32,
    g_score: f32,
    node: (String, BlockPos),
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.f_score.to_bits() == other.f_score.to_bits() && self.node == other.node
    }
}
impl Eq for HeapItem {}

impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .partial_cmp(&self.f_score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.g_score.partial_cmp(&self.g_score).unwrap_or(Ordering::Equal))
    }
}

pub fn plan_path(
    world: &VoxelWorldCache,
    start_dim: &str,
    start_pos: BlockPos,
    goal: &dyn Goal,
    caps: &NavCapabilities,
    config: &NavPlanConfig,
) -> NavPlanResult {
    if goal.is_in_goal(world, start_dim, start_pos) {
        return NavPlanResult {
            start_dim: start_dim.to_string(),
            start_pos,
            reached_goal: true,
            expanded_nodes: 0,
            total_cost: 0.0,
            steps: Vec::new(),
            waypoints: vec![WaypointNode {
                pos: start_pos,
                movement_kind: MovementKindWire::Traverse,
                look_yaw: 0.0,
                look_pitch: 0.0,
                target_face: None,
            }],
        };
    }

    let start_key = (start_dim.to_string(), start_pos);
    let mut open = BinaryHeap::new();
    let mut g_scores: HashMap<(String, BlockPos), f32> = HashMap::new();
    let mut came_from: HashMap<(String, BlockPos), ((String, BlockPos), MovementEdge)> =
        HashMap::new();

    let h0 = goal.heuristic(world, start_dim, start_pos);
    g_scores.insert(start_key.clone(), 0.0);
    open.push(HeapItem {
        f_score: h0 * config.heuristic_weight,
        g_score: 0.0,
        node: start_key.clone(),
    });

    let mut best_partial = start_key.clone();
    let mut best_h = h0;
    let mut expanded = 0usize;
    let mut final_key: Option<(String, BlockPos)> = None;

    while let Some(item) = open.pop() {
        let cur_g = item.g_score;
        if let Some(&known_g) = g_scores.get(&item.node) {
            if cur_g > known_g + 1e-4 {
                continue;
            }
        }
        expanded += 1;
        if goal.is_in_goal(world, &item.node.0, item.node.1) {
            final_key = Some(item.node);
            break;
        }
        if expanded >= config.max_nodes {
            break;
        }

        let neighbors = generate_neighbors(world, &item.node.0, item.node.1, caps);
        for edge in neighbors {
            let next_key = (edge.to_dim.clone(), edge.to_pos);
            let tentative_g = cur_g + edge.cost;
            let is_better = g_scores
                .get(&next_key)
                .map(|&prev| tentative_g < prev)
                .unwrap_or(true);
            if is_better {
                let h = goal.heuristic(world, &next_key.0, next_key.1);
                if h < best_h {
                    best_h = h;
                    best_partial = next_key.clone();
                }
                g_scores.insert(next_key.clone(), tentative_g);
                came_from.insert(next_key.clone(), (item.node.clone(), edge));
                open.push(HeapItem {
                    f_score: tentative_g + h * config.heuristic_weight,
                    g_score: tentative_g,
                    node: next_key,
                });
            }
        }
    }

    let (reached, end_key) = match final_key {
        Some(k) => (true, k),
        None => (false, best_partial),
    };
    let total_cost = g_scores.get(&end_key).copied().unwrap_or(0.0);

    let mut rev_steps = Vec::new();
    let mut cursor = end_key;
    while cursor != start_key {
        if let Some((prev, edge)) = came_from.remove(&cursor) {
            rev_steps.push(edge);
            cursor = prev;
        } else {
            break;
        }
    }
    rev_steps.reverse();

    let mut waypoints = Vec::with_capacity(rev_steps.len() + 1);
    waypoints.push(WaypointNode {
        pos: start_pos,
        movement_kind: MovementKindWire::Traverse,
        look_yaw: rev_steps.first().map(|s| s.look_yaw).unwrap_or(0.0),
        look_pitch: rev_steps.first().map(|s| s.look_pitch).unwrap_or(0.0),
        target_face: None,
    });
    for s in &rev_steps {
        waypoints.push(WaypointNode {
            pos: s.to_pos,
            movement_kind: s.kind,
            look_yaw: s.look_yaw,
            look_pitch: s.look_pitch,
            target_face: s.target_face,
        });
    }

    NavPlanResult {
        start_dim: start_dim.to_string(),
        start_pos,
        reached_goal: reached,
        expanded_nodes: expanded,
        total_cost,
        steps: rev_steps,
        waypoints,
    }
}

pub fn is_path_valid(
    world: &VoxelWorldCache,
    dim: &str,
    waypoints: &[WaypointNode],
) -> bool {
    for wp in waypoints {
        if world.is_hazard(dim, wp.pos) || world.is_hazard(dim, wp.pos.offset(0, 1, 0)) {
            return false;
        }
        if world.is_protected(dim, wp.pos) && world.is_solid(dim, wp.pos) {
            return false;
        }
    }
    true
}
