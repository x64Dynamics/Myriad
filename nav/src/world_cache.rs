use dashmap::DashMap;
use myriad_wire::{block_traits, BlockFace, BlockPos, PaletteEntry, Vec3d};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SectionKey {
    pub dim: String,
    pub cx: i32,
    pub cy: i32,
    pub cz: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockProfile {
    pub block_id: String,
    pub traits: u32,
    pub hardness_millis: u32,
    pub belt_dir: Option<(i8, i8)>,
}

impl BlockProfile {
    pub fn air() -> Self {
        Self {
            block_id: "minecraft:air".to_string(),
            traits: block_traits::AIR | block_traits::PASSABLE,
            hardness_millis: 0,
            belt_dir: None,
        }
    }

    pub fn from_palette(entry: &PaletteEntry) -> Self {
        let mut belt_dir = None;
        if (entry.traits & block_traits::CREATE_BELT) != 0 {
            if entry.block_id.contains("north") {
                belt_dir = Some((0, -1));
            } else if entry.block_id.contains("south") {
                belt_dir = Some((0, 1));
            } else if entry.block_id.contains("west") {
                belt_dir = Some((-1, 0));
            } else {
                belt_dir = Some((1, 0));
            }
        }
        Self {
            block_id: entry.block_id.clone(),
            traits: entry.traits,
            hardness_millis: entry.hardness_millis,
            belt_dir,
        }
    }

    pub fn is_solid(&self) -> bool {
        (self.traits & block_traits::SOLID) != 0 && (self.traits & block_traits::PASSABLE) == 0
    }

    pub fn is_passable(&self) -> bool {
        (self.traits & (block_traits::AIR | block_traits::PASSABLE)) != 0 && !self.is_hazard()
    }

    pub fn is_water(&self) -> bool {
        (self.traits & block_traits::LIQUID_WATER) != 0
    }

    pub fn is_hazard(&self) -> bool {
        (self.traits & (block_traits::HAZARD_LAVA | block_traits::HAZARD_FIRE)) != 0
    }

    pub fn is_climbable(&self) -> bool {
        (self.traits & block_traits::CLIMBABLE) != 0
    }

    pub fn is_unbreakable(&self) -> bool {
        (self.traits & block_traits::UNBREAKABLE) != 0
    }
}

#[derive(Debug, Clone)]
pub struct ChunkSection {
    pub palette: Vec<BlockProfile>,
    pub indices: Vec<u16>,
}

impl ChunkSection {
    pub fn new(palette: Vec<BlockProfile>, mut indices: Vec<u16>) -> Self {
        if indices.len() < 4096 {
            indices.resize(4096, 0);
        } else if indices.len() > 4096 {
            indices.truncate(4096);
        }
        Self { palette, indices }
    }

    #[inline]
    fn idx(lx: i32, ly: i32, lz: i32) -> usize {
        (((ly & 15) as usize) << 8) | (((lz & 15) as usize) << 4) | ((lx & 15) as usize)
    }

    pub fn get(&self, lx: i32, ly: i32, lz: i32) -> Option<&BlockProfile> {
        let i = Self::idx(lx, ly, lz);
        let pal_idx = *self.indices.get(i)? as usize;
        self.palette.get(pal_idx)
    }

    pub fn set(&mut self, lx: i32, ly: i32, lz: i32, profile: BlockProfile) {
        let pal_idx = if let Some(pos) = self
            .palette
            .iter()
            .position(|p| p.block_id == profile.block_id && p.traits == profile.traits)
        {
            pos as u16
        } else {
            self.palette.push(profile);
            (self.palette.len() - 1) as u16
        };
        let i = Self::idx(lx, ly, lz);
        if i < self.indices.len() {
            self.indices[i] = pal_idx;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaystoneNode {
    pub id: String,
    pub name: String,
    pub dim: String,
    pub pos: BlockPos,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevatorColumn {
    pub dim: String,
    pub x: i32,
    pub z: i32,
    pub y_levels: Vec<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortalLink {
    pub src_dim: String,
    pub src_pos: BlockPos,
    pub dst_dim: String,
    pub dst_pos: BlockPos,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtectedZone {
    pub name: String,
    pub dim: String,
    pub min: BlockPos,
    pub max: BlockPos,
}

impl ProtectedZone {
    pub fn contains(&self, dim: &str, pos: BlockPos) -> bool {
        self.dim == dim
            && pos.x >= self.min.x.min(self.max.x)
            && pos.x <= self.min.x.max(self.max.x)
            && pos.y >= self.min.y.min(self.max.y)
            && pos.y <= self.min.y.max(self.max.y)
            && pos.z >= self.min.z.min(self.max.z)
            && pos.z <= self.min.z.max(self.max.z)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotReservation {
    pub bot_id: String,
    pub dim: String,
    pub min: BlockPos,
    pub max: BlockPos,
    pub expires_at_ms: u64,
}

impl BotReservation {
    pub fn contains(&self, dim: &str, pos: BlockPos, now_ms: u64) -> bool {
        now_ms <= self.expires_at_ms
            && self.dim == dim
            && pos.x >= self.min.x.min(self.max.x)
            && pos.x <= self.min.x.max(self.max.x)
            && pos.y >= self.min.y.min(self.max.y)
            && pos.y <= self.min.y.max(self.max.y)
            && pos.z >= self.min.z.min(self.max.z)
            && pos.z <= self.min.z.max(self.max.z)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapCellSample {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_id: String,
    pub traits: u32,
}

pub struct VoxelWorldCache {
    sections: DashMap<SectionKey, ChunkSection>,
    waystones: RwLock<Vec<WaystoneNode>>,
    elevators: RwLock<HashMap<(String, i32, i32), Vec<i32>>>,
    portals: RwLock<Vec<PortalLink>>,
    protected_zones: RwLock<Vec<ProtectedZone>>,
    reservations: RwLock<Vec<BotReservation>>,
    learned_trails: DashMap<(String, BlockPos), u32>,
    spatial_penalties: DashMap<(String, BlockPos), (f32, u64)>,
}

impl Default for VoxelWorldCache {
    fn default() -> Self {
        Self::new()
    }
}

impl VoxelWorldCache {
    pub fn new() -> Self {
        Self {
            sections: DashMap::new(),
            waystones: RwLock::new(Vec::new()),
            elevators: RwLock::new(HashMap::new()),
            portals: RwLock::new(Vec::new()),
            protected_zones: RwLock::new(Vec::new()),
            reservations: RwLock::new(Vec::new()),
            learned_trails: DashMap::new(),
            spatial_penalties: DashMap::new(),
        }
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    pub fn apply_section_delta(
        &self,
        dim: &str,
        cx: i32,
        cy: i32,
        cz: i32,
        palette: &[PaletteEntry],
        indices: &[u16],
    ) {
        let key = SectionKey {
            dim: dim.to_string(),
            cx,
            cy,
            cz,
        };
        let prof_palette: Vec<BlockProfile> = palette.iter().map(BlockProfile::from_palette).collect();

        // Register special traversal blocks discovered inside this section
        for (i, &pal_idx) in indices.iter().enumerate() {
            if let Some(p) = prof_palette.get(pal_idx as usize) {
                if (p.traits & block_traits::ELEVATOR) != 0 {
                    let ly = ((i >> 8) & 15) as i32;
                    let lz = ((i >> 4) & 15) as i32;
                    let lx = (i & 15) as i32;
                    self.register_elevator(dim, cx * 16 + lx, cy * 16 + ly, cz * 16 + lz);
                }
            }
        }

        let section = ChunkSection::new(prof_palette, indices.to_vec());
        self.sections.insert(key, section);
    }

    pub fn set_block(&self, dim: &str, pos: BlockPos, profile: BlockProfile) {
        if (profile.traits & block_traits::ELEVATOR) != 0 {
            self.register_elevator(dim, pos.x, pos.y, pos.z);
        }
        let cx = pos.x.div_euclid(16);
        let cy = pos.y.div_euclid(16);
        let cz = pos.z.div_euclid(16);
        let lx = pos.x.rem_euclid(16);
        let ly = pos.y.rem_euclid(16);
        let lz = pos.z.rem_euclid(16);
        let key = SectionKey {
            dim: dim.to_string(),
            cx,
            cy,
            cz,
        };
        let mut entry = self
            .sections
            .entry(key)
            .or_insert_with(|| ChunkSection::new(vec![BlockProfile::air()], vec![0; 4096]));
        entry.set(lx, ly, lz, profile);
    }

    pub fn fill_flat_ground(&self, dim: &str, min_x: i32, max_x: i32, y: i32, min_z: i32, max_z: i32) {
        let stone = BlockProfile {
            block_id: "minecraft:stone".to_string(),
            traits: block_traits::SOLID,
            hardness_millis: 1500,
            belt_dir: None,
        };
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                self.set_block(dim, BlockPos::new(x, y, z), stone.clone());
                self.set_block(dim, BlockPos::new(x, y + 1, z), BlockProfile::air());
                self.set_block(dim, BlockPos::new(x, y + 2, z), BlockProfile::air());
                self.set_block(dim, BlockPos::new(x, y + 3, z), BlockProfile::air());
            }
        }
    }

    pub fn get_block(&self, dim: &str, pos: BlockPos) -> Option<BlockProfile> {
        let key = SectionKey {
            dim: dim.to_string(),
            cx: pos.x.div_euclid(16),
            cy: pos.y.div_euclid(16),
            cz: pos.z.div_euclid(16),
        };
        let sec = self.sections.get(&key)?;
        sec.get(
            pos.x.rem_euclid(16),
            pos.y.rem_euclid(16),
            pos.z.rem_euclid(16),
        )
        .cloned()
    }

    pub fn block_or_air(&self, dim: &str, pos: BlockPos) -> BlockProfile {
        self.get_block(dim, pos).unwrap_or_else(BlockProfile::air)
    }

    pub fn is_chunk_loaded(&self, dim: &str, pos: BlockPos) -> bool {
        let key = SectionKey {
            dim: dim.to_string(),
            cx: pos.x.div_euclid(16),
            cy: pos.y.div_euclid(16),
            cz: pos.z.div_euclid(16),
        };
        self.sections.contains_key(&key)
    }

    pub fn is_solid(&self, dim: &str, pos: BlockPos) -> bool {
        self.get_block(dim, pos).map(|b| b.is_solid()).unwrap_or(false)
    }

    pub fn is_passable(&self, dim: &str, pos: BlockPos) -> bool {
        self.get_block(dim, pos).map(|b| b.is_passable()).unwrap_or(true)
    }

    pub fn is_water(&self, dim: &str, pos: BlockPos) -> bool {
        self.get_block(dim, pos).map(|b| b.is_water()).unwrap_or(false)
    }

    pub fn is_hazard(&self, dim: &str, pos: BlockPos) -> bool {
        self.get_block(dim, pos).map(|b| b.is_hazard()).unwrap_or(false)
    }

    pub fn has_lava_adjacent(&self, dim: &str, pos: BlockPos) -> bool {
        let offsets = [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ];
        offsets.iter().any(|&(dx, dy, dz)| {
            self.get_block(dim, pos.offset(dx, dy, dz))
                .map(|b| (b.traits & block_traits::HAZARD_LAVA) != 0)
                .unwrap_or(false)
        })
    }

    pub fn has_falling_block_above(&self, dim: &str, pos: BlockPos) -> bool {
        self.get_block(dim, pos.offset(0, 1, 0))
            .map(|b| (b.traits & block_traits::GRAVITY_BLOCK) != 0)
            .unwrap_or(false)
    }

    pub fn register_waystone(&self, node: WaystoneNode) {
        let mut guard = self.waystones.write();
        if !guard.iter().any(|w| w.id == node.id) {
            guard.push(node);
        }
    }

    pub fn waystones_in_dim(&self, dim: &str) -> Vec<WaystoneNode> {
        self.waystones
            .read()
            .iter()
            .filter(|w| w.dim == dim)
            .cloned()
            .collect()
    }

    pub fn register_elevator(&self, dim: &str, x: i32, y: i32, z: i32) {
        let mut guard = self.elevators.write();
        let entry = guard.entry((dim.to_string(), x, z)).or_default();
        if !entry.contains(&y) {
            entry.push(y);
            entry.sort_unstable();
        }
    }

    pub fn elevator_targets(&self, dim: &str, x: i32, y: i32, z: i32) -> Vec<i32> {
        self.elevators
            .read()
            .get(&(dim.to_string(), x, z))
            .map(|levels| levels.iter().copied().filter(|&ly| ly != y).collect())
            .unwrap_or_default()
    }

    pub fn register_portal(&self, link: PortalLink) {
        self.portals.write().push(link);
    }

    pub fn portals_from(&self, dim: &str, pos: BlockPos) -> Vec<PortalLink> {
        self.portals
            .read()
            .iter()
            .filter(|p| p.src_dim == dim && p.src_pos == pos)
            .cloned()
            .collect()
    }

    pub fn add_protected_zone(&self, zone: ProtectedZone) {
        let mut guard = self.protected_zones.write();
        guard.retain(|z| z.name != zone.name);
        guard.push(zone);
    }

    pub fn protected_zones(&self) -> Vec<ProtectedZone> {
        self.protected_zones.read().clone()
    }

    pub fn is_protected(&self, dim: &str, pos: BlockPos) -> bool {
        self.protected_zones
            .read()
            .iter()
            .any(|z| z.contains(dim, pos))
    }

    pub fn set_reservation(&self, res: BotReservation) {
        let mut guard = self.reservations.write();
        guard.retain(|r| r.bot_id != res.bot_id && r.expires_at_ms >= res.expires_at_ms.saturating_sub(60_000));
        guard.push(res);
    }

    pub fn reservation_penalty(&self, dim: &str, pos: BlockPos, bot_id: &str, now_ms: u64) -> f32 {
        let guard = self.reservations.read();
        for r in guard.iter() {
            if r.bot_id != bot_id && r.contains(dim, pos, now_ms) {
                return 28.0;
            }
        }
        0.0
    }

    pub fn record_learned_trail(&self, dim: &str, pos: BlockPos) {
        let key = (dim.to_string(), pos);
        let mut entry = self.learned_trails.entry(key).or_insert(0);
        *entry = (*entry).saturating_add(1).min(1000);
    }

    pub fn trail_cost_multiplier(&self, dim: &str, pos: BlockPos) -> f32 {
        if let Some(cnt) = self.learned_trails.get(&(dim.to_string(), pos)) {
            if *cnt > 0 {
                return (1.0 - (*cnt as f32 * 0.04)).clamp(0.72, 1.0);
            }
        }
        1.0
    }

    pub fn add_spatial_penalty(
        &self,
        dim: &str,
        center: BlockPos,
        radius: i32,
        penalty: f32,
        expires_at_ms: u64,
    ) {
        let r = radius.clamp(0, 4);
        for dy in -1..=1 {
            for dx in -r..=r {
                for dz in -r..=r {
                    let dist = ((dx * dx + dy * dy + dz * dz) as f32).sqrt();
                    let delta = penalty / (1.0 + dist);
                    let pos = center.offset(dx, dy, dz);
                    let key = (dim.to_string(), pos);
                    let mut entry = self.spatial_penalties.entry(key).or_insert((0.0, expires_at_ms));
                    entry.0 = (entry.0 + delta).min(120.0);
                    entry.1 = entry.1.max(expires_at_ms);
                }
            }
        }
    }

    pub fn spatial_penalty(&self, dim: &str, pos: BlockPos, now_ms: u64) -> f32 {
        if let Some(entry) = self.spatial_penalties.get(&(dim.to_string(), pos)) {
            if now_ms == 0 || now_ms <= entry.1 {
                return entry.0;
            }
        }
        0.0
    }

    pub fn learned_trail_count(&self) -> usize {
        self.learned_trails.len()
    }

    pub fn active_penalty_count(&self, now_ms: u64) -> usize {
        self.spatial_penalties
            .iter()
            .filter(|e| now_ms == 0 || now_ms <= e.value().1)
            .count()
    }

    pub fn raycast_los(&self, dim: &str, eye: Vec3d, target: BlockPos, face: Option<BlockFace>) -> bool {
        let (fx, fy, fz) = match face {
            Some(f) => {
                let (nx, ny, nz) = f.normal();
                (
                    target.x as f64 + 0.5 + nx as f64 * 0.49,
                    target.y as f64 + 0.5 + ny as f64 * 0.49,
                    target.z as f64 + 0.5 + nz as f64 * 0.49,
                )
            }
            None => (target.x as f64 + 0.5, target.y as f64 + 0.5, target.z as f64 + 0.5),
        };
        let end = Vec3d::new(fx, fy, fz);
        let dist = eye.distance(end);
        if dist < 0.05 {
            return true;
        }
        let steps = ((dist * 10.0).ceil() as usize).max(4);
        for s in 1..steps {
            let t = (s as f64) / (steps as f64);
            let sample = BlockPos::new(
                (eye.x + (end.x - eye.x) * t).floor() as i32,
                (eye.y + (end.y - eye.y) * t).floor() as i32,
                (eye.z + (end.z - eye.z) * t).floor() as i32,
            );
            if sample == target {
                return true;
            }
            if self.is_solid(dim, sample) {
                return false;
            }
        }
        true
    }

    pub fn sample_top_surface(&self, dim: &str, min_x: i32, max_x: i32, min_z: i32, max_z: i32) -> Vec<MapCellSample> {
        let mut cells = Vec::new();
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                // Scan top-down across cached sections at (x, z)
                let cx = x.div_euclid(16);
                let cz = z.div_euclid(16);
                let mut best: Option<MapCellSample> = None;
                for entry in self.sections.iter() {
                    let k = entry.key();
                    if k.dim == dim && k.cx == cx && k.cz == cz {
                        let lx = x.rem_euclid(16);
                        let lz = z.rem_euclid(16);
                        for ly in (0..16).rev() {
                            if let Some(prof) = entry.value().get(lx, ly, lz) {
                                if (prof.traits & block_traits::AIR) == 0 {
                                    let wy = k.cy * 16 + ly;
                                    if best.as_ref().map(|b| wy > b.y).unwrap_or(true) {
                                        best = Some(MapCellSample {
                                            x,
                                            y: wy,
                                            z,
                                            block_id: prof.block_id.clone(),
                                            traits: prof.traits,
                                        });
                                    }
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Some(c) = best {
                    cells.push(c);
                }
            }
        }
        cells
    }

    pub fn sample_surface_grid(
        &self,
        dim: &str,
        center_x: i32,
        center_z: i32,
        ref_y: i32,
        radius: i32,
    ) -> Vec<MapCellSample> {
        let mut cells = Vec::new();
        let max_y = ref_y + 24;
        let min_y = (ref_y - 24).max(-64);
        for x in (center_x - radius)..=(center_x + radius) {
            for z in (center_z - radius)..=(center_z + radius) {
                for y in (min_y..=max_y).rev() {
                    if let Some(prof) = self.get_block(dim, BlockPos::new(x, y, z)) {
                        if (prof.traits & block_traits::AIR) == 0 && !prof.block_id.ends_with(":air") {
                            cells.push(MapCellSample {
                                x,
                                y,
                                z,
                                block_id: prof.block_id,
                                traits: prof.traits,
                            });
                            break;
                        }
                    }
                }
            }
        }
        cells
    }

    pub fn find_nearest_block_matching(
        &self,
        dim: &str,
        origin: BlockPos,
        query: &str,
        radius_xz: i32,
        radius_y: i32,
    ) -> Option<(BlockPos, String)> {
        let mut best: Option<(i64, BlockPos, String)> = None;
        for dy in -radius_y..=radius_y {
            let y = origin.y + dy;
            for dx in -radius_xz..=radius_xz {
                for dz in -radius_xz..=radius_xz {
                    let pos = BlockPos::new(origin.x + dx, y, origin.z + dz);
                    if let Some(prof) = self.get_block(dim, pos) {
                        if (prof.traits & block_traits::AIR) != 0 || prof.is_unbreakable() {
                            continue;
                        }
                        if block_id_matches_query(&prof.block_id, prof.traits, query) {
                            let d2 = (dx as i64) * (dx as i64) + (dy as i64) * (dy as i64) + (dz as i64) * (dz as i64);
                            if best.as_ref().map(|(bd, _, _)| d2 < *bd).unwrap_or(true) {
                                best = Some((d2, pos, prof.block_id));
                            }
                        }
                    }
                }
            }
        }
        best.map(|(_, p, id)| (p, id))
    }

    pub fn summarize_surroundings(&self, dim: &str, origin: BlockPos, radius: i32) -> Vec<(String, usize)> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for dy in -3..=5 {
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if let Some(prof) = self.get_block(dim, BlockPos::new(origin.x + dx, origin.y + dy, origin.z + dz)) {
                        if (prof.traits & block_traits::AIR) != 0 || prof.block_id == "minecraft:bedrock" {
                            continue;
                        }
                        *counts.entry(prof.block_id).or_insert(0) += 1;
                    }
                }
            }
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list.truncate(12);
        list
    }
}

pub fn block_id_matches_query(block_id: &str, traits: u32, query: &str) -> bool {
    let bid = block_id.to_ascii_lowercase();
    let q = query
        .trim()
        .trim_start_matches("minecraft:")
        .to_ascii_lowercase();
    match q.as_str() {
        "wood" | "log" | "logs" | "tree" | "trees" => {
            bid.contains("_log") || bid.contains("_stem") || bid.ends_with("_wood")
        }
        "iron" | "iron_ingot" | "raw_iron" | "iron_ore" => bid.contains("iron_ore"),
        "coal" | "coal_ore" | "fuel" => bid.contains("coal_ore"),
        "diamond" | "diamonds" | "diamond_ore" => bid.contains("diamond_ore"),
        "gold" | "gold_ingot" | "gold_ore" => bid.contains("gold_ore"),
        "copper" | "copper_ore" => bid.contains("copper_ore"),
        "stone" | "cobble" | "cobblestone" => {
            bid == "minecraft:stone" || bid == "minecraft:cobblestone" || bid == "minecraft:deepslate"
        }
        "chest" | "container" | "storage" => (traits & block_traits::CONTAINER) != 0 || bid.contains("chest") || bid.contains("barrel"),
        "sand" => bid.contains("sand") && !bid.contains("sandstone"),
        "dirt" => bid == "minecraft:dirt" || bid == "minecraft:grass_block",
        _ => bid.contains(&q),
    }
}
