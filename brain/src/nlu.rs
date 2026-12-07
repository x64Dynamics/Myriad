use crate::bridges::llm_client::ProceduralStepDto;
use myriad_wire::{BlockPos, Vec3d};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IntentKind {
    CollectPlayerLoot,
    BringItems { item: String, qty: u32 },
    SortStorage { mode: String },
    SplitFurnaces { item: String },
    MineResource { item: String, qty: u32 },
    QuarryArea { depth_y: i32 },
    BuildSchematic { name: String, origin: Option<BlockPos> },
    WireRedstone { circuit: String, count: u32 },
    DiagnoseRedstone { origin: Option<BlockPos> },
    CraftItem { item: String, qty: u32 },
    MaintainStock { item: String, qty: u32 },
    CompareStrategies { item: String },
    BalanceFactory,
    HarvestFarm { crop: Option<String> },
    RollVillager { enchantment: String, min_level: u16 },
    RescueTeammate { bot_name: String },
    FollowPlayer,
    GuardPlayer,
    ComeToPlayer,
    GoToCoords { pos: Vec3d, label: String },
    ExploreArea { radius: u32, direction: Option<String> },
    HuntHostiles { radius: u32 },
    DropItems { item: Option<String>, qty: Option<u32> },
    StopTask,
    PauseBot,
    ResumeBot,
    StatusReport,
    ApproveAction { approval_id: String, approved: bool },
    ChatConversation { message: String, kind: String },
    ProceduralPlan {
        summary: String,
        steps: Vec<ProceduralStepDto>,
        reply: String,
    },
    HelpOrUnknown { raw: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedIntent {
    pub intent: IntentKind,
    pub confidence: f32,
    pub target_bot: Option<String>,
    pub raw_text: String,
    pub trace_tags: Vec<String>,
}

pub struct OfflineNlu {
    known_bots: Vec<String>,
    known_items: Vec<(String, Vec<String>)>,
}

impl Default for OfflineNlu {
    fn default() -> Self {
        Self::new(&["Kyro".into(), "Kingo".into(), "ScoutProto".into()])
    }
}

impl OfflineNlu {
    pub fn new(bot_names: &[String]) -> Self {
        let items = vec![
            ("minecraft:torch".into(), vec!["torch", "torches"].into_iter().map(String::from).collect()),
            ("minecraft:diamond".into(), vec!["diamond", "diamonds"].into_iter().map(String::from).collect()),
            ("minecraft:diamond_ore".into(), vec!["diamond ore", "diamonds ore"].into_iter().map(String::from).collect()),
            ("minecraft:nether_star".into(), vec!["nether star", "nether stars"].into_iter().map(String::from).collect()),
            ("minecraft:beacon".into(), vec!["beacon", "beacons"].into_iter().map(String::from).collect()),
            ("minecraft:netherite_ingot".into(), vec!["netherite", "netherite ingot", "netherite ingots"].into_iter().map(String::from).collect()),
            ("minecraft:iron_ingot".into(), vec!["iron", "iron ingot", "iron ingots", "iron ore"].into_iter().map(String::from).collect()),
            ("minecraft:gold_ingot".into(), vec!["gold", "gold ore", "gold ingot"].into_iter().map(String::from).collect()),
            ("minecraft:coal".into(), vec!["coal", "coal ore", "fuel"].into_iter().map(String::from).collect()),
            ("minecraft:cobblestone".into(), vec!["cobble", "cobblestone", "stone"].into_iter().map(String::from).collect()),
            ("minecraft:oak_log".into(), vec!["wood", "logs", "log", "oak log", "oak logs", "oak tree", "oak trees", "tree", "trees"].into_iter().map(String::from).collect()),
            ("minecraft:oak_planks".into(), vec!["planks", "oak planks"].into_iter().map(String::from).collect()),
            ("minecraft:stick".into(), vec!["stick", "sticks"].into_iter().map(String::from).collect()),
            ("minecraft:firework_rocket".into(), vec!["rocket", "rockets", "firework"].into_iter().map(String::from).collect()),
            ("minecraft:cooked_beef".into(), vec!["steak", "food", "beef"].into_iter().map(String::from).collect()),
            ("minecraft:redstone".into(), vec!["redstone", "redstone dust"].into_iter().map(String::from).collect()),
            ("minecraft:wheat".into(), vec!["wheat", "crops", "farm"].into_iter().map(String::from).collect()),
            ("gt:steel_ingot".into(), vec!["steel", "steel ingot", "steel ingots"].into_iter().map(String::from).collect()),
            ("gt:lv_circuit".into(), vec!["lv circuit", "lv circuits", "electronic circuit", "electronic circuits", "circuits"].into_iter().map(String::from).collect()),
        ];
        Self {
            known_bots: bot_names.to_vec(),
            known_items: items,
        }
    }

    pub fn register_bot_name(&mut self, name: &str) {
        if !self.known_bots.iter().any(|b| b.eq_ignore_ascii_case(name)) {
            self.known_bots.push(name.to_string());
        }
    }

    pub fn register_registry_items(&mut self, entries: &[(String, String)]) {
        for (id, display) in entries {
            let short = id.split(':').nth(1).unwrap_or(id).replace(['_', '.'], " ");
            let disp_low = display.trim().to_ascii_lowercase();
            let mut aliases = vec![short, id.to_ascii_lowercase()];
            if !disp_low.is_empty() && !aliases.contains(&disp_low) {
                aliases.push(disp_low);
            }
            if let Some(existing) = self.known_items.iter_mut().find(|(k, _)| k == id) {
                for a in aliases {
                    if !existing.1.contains(&a) {
                        existing.1.push(a);
                    }
                }
            } else {
                self.known_items.push((id.clone(), aliases));
            }
        }
    }

    pub fn parse(&self, raw: &str) -> ParsedIntent {
        let cleaned = raw
            .trim()
            .trim_start_matches("!myriad ")
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let tokens: Vec<&str> = cleaned.split_whitespace().collect();

        let target_bot = self.extract_target_bot(&cleaned, &tokens);
        let qty = self.extract_quantity(&cleaned, &tokens);
        let item = self.extract_item(&cleaned);
        let coords = self.extract_coords(&tokens);

        // 0. Safety Gate Approvals (/approve <id> | deny <id>)
        if let Some(first) = tokens.first().copied() {
            if first == "approve" || first == "deny" || first == "reject" {
                let approved = first == "approve";
                let approval_id = tokens
                    .get(1)
                    .map(|s| (*s).trim_start_matches('#').to_string())
                    .unwrap_or_else(|| "all".to_string());
                return ParsedIntent {
                    intent: IntentKind::ApproveAction {
                        approval_id,
                        approved,
                    },
                    confidence: 0.99,
                    target_bot: None,
                    raw_text: raw.to_string(),
                    trace_tags: vec!["safety".into(), "approval".into()],
                };
            }
        }

        // 1. Player inventory full / loot pickup
        if cleaned.contains("inventory is full")
            || cleaned.contains("inv is full")
            || cleaned.contains("inv full")
            || cleaned.contains("grab my loot")
            || cleaned.contains("take my items")
            || cleaned.contains("pick up my drops")
            || cleaned.contains("pickup my drops")
            || cleaned.contains("come take these")
            || cleaned.contains("someone come to me")
        {
            return ParsedIntent {
                intent: IntentKind::CollectPlayerLoot,
                confidence: 0.96,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["cnp".into(), "loot_pickup".into()],
            };
        }

        // 2. Rescue / gravestone
        if cleaned.contains("rescue") || cleaned.contains("gravestone") || cleaned.contains("died") {
            let fallen = target_bot
                .clone()
                .unwrap_or_else(|| "Kyro".to_string());
            return ParsedIntent {
                intent: IntentKind::RescueTeammate { bot_name: fallen },
                confidence: 0.93,
                target_bot: None,
                raw_text: raw.to_string(),
                trace_tags: vec!["combat".into(), "rescue".into()],
            };
        }

        // 3. Pause / Resume / StopTask / Status
        if cleaned.starts_with("pause") || cleaned.contains("stop working") || cleaned.contains("halt") {
            return ParsedIntent {
                intent: IntentKind::PauseBot,
                confidence: 0.95,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["control".into()],
            };
        }
        if cleaned == "stop"
            || cleaned.starts_with("stop ")
            || cleaned.contains("cancel")
            || cleaned.contains("stand down")
            || cleaned.contains("wait here")
            || cleaned.contains("nevermind")
            || cleaned.contains("stay there")
        {
            return ParsedIntent {
                intent: IntentKind::StopTask,
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["control".into(), "stop".into()],
            };
        }
        if cleaned.starts_with("resume") || cleaned.contains("back to work") || cleaned.contains("continue") {
            return ParsedIntent {
                intent: IntentKind::ResumeBot,
                confidence: 0.95,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["control".into()],
            };
        }
        if cleaned == "status"
            || cleaned.contains("what are you doing")
            || cleaned.contains("bot status")
            || cleaned.contains("where are you")
            || cleaned.contains("what do you have")
        {
            return ParsedIntent {
                intent: IntentKind::StatusReport,
                confidence: 0.95,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["status".into()],
            };
        }

        // 3b. Native multi-clause procedural action planner ("chop 4 oak logs then craft planks and bring them to me")
        if let Some(chain) = self.parse_procedural_chain(raw, &cleaned, &target_bot) {
            return chain;
        }

        // 4. Compare multi-strategy routes
        if cleaned.contains("compare strateg")
            || cleaned.contains("best way to get")
            || cleaned.contains("how should we get")
            || cleaned.contains("strategies for")
        {
            return ParsedIntent {
                intent: IntentKind::CompareStrategies {
                    item: item.unwrap_or_else(|| "minecraft:iron_ingot".into()),
                },
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["strategy".into()],
            };
        }

        // 5. Redstone & Schematics
        if cleaned.contains("diagnose") || cleaned.contains("why did") || cleaned.contains("clogged") || cleaned.contains("broken redstone") {
            return ParsedIntent {
                intent: IntentKind::DiagnoseRedstone { origin: coords },
                confidence: 0.92,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["redstone".into(), "diagnose".into()],
            };
        }
        if cleaned.contains(".schem") || cleaned.contains(".litematic") || (cleaned.contains("build") && cleaned.contains("schematic")) {
            let name = tokens
                .iter()
                .find(|t| t.ends_with(".schem") || t.ends_with(".litematic") || t.ends_with(".nbt"))
                .map(|s| (*s).to_string())
                .unwrap_or_else(|| "default.schem".to_string());
            return ParsedIntent {
                intent: IntentKind::BuildSchematic { name, origin: coords },
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["redstone".into(), "schematic".into()],
            };
        }
        if cleaned.contains("wire") || cleaned.contains("auto smelter") || cleaned.contains("item sorter") {
            let circuit = if cleaned.contains("smelter") {
                "super_smelter"
            } else if cleaned.contains("clock") {
                "hopper_clock"
            } else if cleaned.contains("shutoff") {
                "chest_shutoff"
            } else {
                "item_sorter"
            };
            return ParsedIntent {
                intent: IntentKind::WireRedstone {
                    circuit: circuit.to_string(),
                    count: qty.unwrap_or(8),
                },
                confidence: 0.91,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["redstone".into(), "wire".into()],
            };
        }

        // 6. Sort storage / Mouse tweaks furnace split
        if (tokens.iter().any(|&t| t == "sort" || t == "organize" || t == "tidy"))
            && (cleaned.contains("chest") || cleaned.contains("storage") || cleaned.contains("base"))
        {
            let mode = if cleaned.contains("mod") {
                "by_mod"
            } else if cleaned.contains("alpha") || cleaned.contains("name") {
                "alphabetical"
            } else if cleaned.contains("count") || cleaned.contains("amount") {
                "by_count"
            } else {
                "by_category"
            };
            return ParsedIntent {
                intent: IntentKind::SortStorage {
                    mode: mode.to_string(),
                },
                confidence: 0.95,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["qol".into(), "sort".into()],
            };
        }
        if cleaned.contains("split") && (cleaned.contains("furnace") || cleaned.contains("smelt") || cleaned.contains("evenly")) {
            return ParsedIntent {
                intent: IntentKind::SplitFurnaces {
                    item: item.unwrap_or_else(|| "minecraft:coal".into()),
                },
                confidence: 0.93,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["qol".into(), "split".into()],
            };
        }

        // 7. Follow / Guard / Come Here / Go To Coords / Explore
        if cleaned.contains("follow me") || cleaned.contains("follow ") || cleaned == "follow" {
            return ParsedIntent {
                intent: IntentKind::FollowPlayer,
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["concierge".into(), "follow".into()],
            };
        }
        if cleaned.contains("guard me") || cleaned.contains("protect me") || cleaned.contains("watch my back") {
            return ParsedIntent {
                intent: IntentKind::GuardPlayer,
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["combat".into(), "guard".into()],
            };
        }
        if cleaned.contains("come here")
            || cleaned.contains("come to me")
            || cleaned.contains("over here")
            || cleaned.contains("come over")
            || cleaned.contains("get over here")
            || cleaned.contains("fly to me")
            || cleaned.contains("fly here")
            || cleaned.contains("glide to me")
            || cleaned == "come"
        {
            return ParsedIntent {
                intent: IntentKind::ComeToPlayer,
                confidence: 0.95,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["navigation".into(), "come_here".into()],
            };
        }
        if let Some(c) = coords {
            if cleaned.contains("go")
                || cleaned.contains("walk")
                || cleaned.contains("head")
                || cleaned.contains("move")
                || cleaned.contains("run")
                || cleaned.contains("travel")
                || cleaned.contains("fly")
                || cleaned.contains("glide")
                || cleaned.contains("soar")
                || cleaned.contains("elytra")
                || cleaned.contains("wings")
                || cleaned.contains("rocket")
            {
                return ParsedIntent {
                    intent: IntentKind::GoToCoords {
                        pos: Vec3d::new(c.x as f64 + 0.5, c.y as f64, c.z as f64 + 0.5),
                        label: format!("({}, {}, {})", c.x, c.y, c.z),
                    },
                    confidence: 0.95,
                    target_bot,
                    raw_text: raw.to_string(),
                    trace_tags: vec!["navigation".into(), "coords".into()],
                };
            }
        }
        // 2-number coordinate fallback: "go to x z" -> wait for y resolution later via negative sentinel or keep y=64
        if cleaned.contains("explore")
            || cleaned.contains("scout")
            || cleaned.contains("look around")
            || cleaned.contains("wander")
            || cleaned.contains("patrol")
        {
            let dir = ["north", "south", "east", "west"]
                .iter()
                .find(|d| cleaned.contains(**d))
                .map(|d| (*d).to_string());
            return ParsedIntent {
                intent: IntentKind::ExploreArea {
                    radius: qty.unwrap_or(18).clamp(6, 64),
                    direction: dir,
                },
                confidence: 0.91,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["explore".into()],
            };
        }

        // 8. Drop items to player
        if cleaned.contains("drop") || cleaned.contains("give me") || cleaned.contains("hand me") || cleaned.contains("toss me") {
            return ParsedIntent {
                intent: IntentKind::DropItems { item, qty },
                confidence: 0.90,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["courier".into(), "drop".into()],
            };
        }

        // 9. Keep in stock / Autopilot thresholds & Crafting
        if cleaned.contains("keep") && (cleaned.contains("stock") || cleaned.contains("stocked") || cleaned.contains("buffer")) {
            return ParsedIntent {
                intent: IntentKind::MaintainStock {
                    item: item.unwrap_or_else(|| "gt:steel_ingot".into()),
                    qty: qty.unwrap_or(64),
                },
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["modpack".into(), "stock".into()],
            };
        }
        if cleaned.contains("craft") || cleaned.contains("make me") || cleaned.contains("smelt") {
            return ParsedIntent {
                intent: IntentKind::CraftItem {
                    item: item.unwrap_or_else(|| "minecraft:torch".into()),
                    qty: qty.unwrap_or(4),
                },
                confidence: 0.91,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["modpack".into(), "craft".into()],
            };
        }
        if cleaned.contains("balance") && (cleaned.contains("factory") || cleaned.contains("power") || cleaned.contains("machine") || cleaned.contains("line")) {
            return ParsedIntent {
                intent: IntentKind::BalanceFactory,
                confidence: 0.92,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["factory".into()],
            };
        }

        // 10. Bring / Deliver items
        if cleaned.contains("bring me") || cleaned.contains("get me") || cleaned.contains("restock") || cleaned.contains("deliver") {
            return ParsedIntent {
                intent: IntentKind::BringItems {
                    item: item.unwrap_or_else(|| "minecraft:torch".into()),
                    qty: qty.unwrap_or(64),
                },
                confidence: 0.93,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["courier".into()],
            };
        }

        // 11. Hunt hostiles
        if cleaned.contains("kill") || cleaned.contains("attack") || cleaned.contains("hunt") || cleaned.contains("hostile") || cleaned.contains("zombie") || cleaned.contains("skeleton") {
            return ParsedIntent {
                intent: IntentKind::HuntHostiles { radius: qty.unwrap_or(14) },
                confidence: 0.91,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["combat".into()],
            };
        }

        // 12. Mine / Quarry / Chop / Gather
        if cleaned.contains("quarry") || cleaned.contains("excavate") {
            return ParsedIntent {
                intent: IntentKind::QuarryArea { depth_y: -54 },
                confidence: 0.92,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["mining".into(), "quarry".into()],
            };
        }
        if cleaned.contains("mine")
            || cleaned.contains("dig")
            || cleaned.contains("chop")
            || cleaned.contains("gather")
            || cleaned.contains("cut ")
            || cleaned.contains("get some")
        {
            let default_res = if cleaned.contains("chop") || cleaned.contains("tree") || cleaned.contains("wood") || cleaned.contains("log") {
                "minecraft:oak_log"
            } else {
                "minecraft:iron_ore"
            };
            return ParsedIntent {
                intent: IntentKind::MineResource {
                    item: item.unwrap_or_else(|| default_res.into()),
                    qty: qty.unwrap_or(6),
                },
                confidence: 0.91,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["mining".into(), "gather".into()],
            };
        }

        // 13. Farm / Villager
        if cleaned.contains("harvest") || cleaned.contains("replant") || cleaned.contains("breed") || cleaned.contains("farm") {
            return ParsedIntent {
                intent: IntentKind::HarvestFarm { crop: item },
                confidence: 0.90,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["farming".into()],
            };
        }
        if cleaned.contains("villager") || cleaned.contains("mending") || cleaned.contains("lectern") {
            return ParsedIntent {
                intent: IntentKind::RollVillager {
                    enchantment: if cleaned.contains("unbreaking") {
                        "minecraft:unbreaking".into()
                    } else {
                        "minecraft:mending".into()
                    },
                    min_level: 1,
                },
                confidence: 0.92,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["villager".into()],
            };
        }

        // 14. Conversational / Casual Greetings / Questions
        let is_greeting = tokens.iter().any(|t| {
            let w = t.trim_matches(|c: char| !c.is_alphanumeric());
            matches!(w, "hi" | "hey" | "hello" | "yo" | "sup" | "morning" | "evening" | "thanks" | "thank" | "ty" | "gg" | "nice")
        });
        let is_question = cleaned.ends_with('?')
            || cleaned.contains("how are you")
            || cleaned.contains("what's up")
            || cleaned.contains("whats up")
            || cleaned.contains("who are you")
            || cleaned.contains("can you")
            || is_greeting;
        if is_question || tokens.len() <= 8 {
            return ParsedIntent {
                intent: IntentKind::ChatConversation {
                    message: raw.to_string(),
                    kind: if is_greeting { "greeting".into() } else { "social".into() },
                },
                confidence: if is_greeting { 0.85 } else { 0.35 },
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["chat".into()],
            };
        }

        ParsedIntent {
            intent: IntentKind::HelpOrUnknown {
                raw: raw.to_string(),
            },
            confidence: 0.20,
            target_bot,
            raw_text: raw.to_string(),
            trace_tags: vec!["unknown".into()],
        }
    }

    fn extract_target_bot(&self, cleaned: &str, tokens: &[&str]) -> Option<String> {
        for bot in &self.known_bots {
            let bl = bot.to_ascii_lowercase();
            if tokens.iter().any(|t| t.trim_matches(|c: char| !c.is_alphanumeric()) == bl)
                || cleaned.starts_with(&bl)
            {
                return Some(bot.clone());
            }
        }
        None
    }

    fn extract_quantity(&self, cleaned: &str, tokens: &[&str]) -> Option<u32> {
        if cleaned.contains("half a stack") || cleaned.contains("half stack") {
            return Some(32);
        }
        for (i, &tok) in tokens.iter().enumerate() {
            if let Ok(n) = tok.parse::<u32>() {
                if let Some(&next) = tokens.get(i + 1) {
                    if next.starts_with("stack") {
                        return Some(n * 64);
                    }
                }
                if (1..=4096).contains(&n) {
                    return Some(n);
                }
            }
        }
        if cleaned.contains("a stack") {
            return Some(64);
        }
        None
    }

    fn extract_item(&self, cleaned: &str) -> Option<String> {
        // Longer alias match first to prefer "diamond ore" over "diamond"
        let mut best: Option<(usize, String)> = None;
        for (id, aliases) in &self.known_items {
            for alias in aliases {
                if cleaned.contains(alias.as_str()) {
                    let score = alias.len();
                    if best.as_ref().map(|(bs, _)| score > *bs).unwrap_or(true) {
                        best = Some((score, id.clone()));
                    }
                }
            }
        }
        best.map(|(_, id)| id)
    }

    fn extract_coords(&self, tokens: &[&str]) -> Option<BlockPos> {
        let nums: Vec<i32> = tokens
            .iter()
            .filter_map(|t| {
                let clean = t.trim_matches(|c: char| c == ',' || c == '(' || c == ')' || c == 'x' || c == 'y' || c == 'z' || c == '=');
                clean.parse::<f64>().ok().map(|v| v.round() as i32)
            })
            .collect();
        if nums.len() >= 3 {
            let n = nums.len();
            Some(BlockPos::new(nums[n - 3], nums[n - 2], nums[n - 1]))
        } else {
            None
        }
    }

    fn parse_procedural_chain(
        &self,
        raw: &str,
        cleaned: &str,
        target_bot: &Option<String>,
    ) -> Option<ParsedIntent> {
        if cleaned.contains("harvest and replant")
            || cleaned.contains("inventory is full")
            || cleaned.contains("inv is full")
            || cleaned.contains("pick up drops")
            || cleaned.contains("pickup drops")
        {
            return None;
        }
        let has_multi_sep = cleaned.contains(" and then ")
            || cleaned.contains(", then ")
            || cleaned.contains(" then ")
            || cleaned.contains(" after that ")
            || cleaned.contains(" and ");
        if !has_multi_sep {
            return None;
        }

        let normalized = cleaned
            .replace(" and then ", "\n")
            .replace(", then ", "\n")
            .replace(" after that ", "\n")
            .replace(" then ", "\n")
            .replace(" and ", "\n");
        let clauses: Vec<&str> = normalized
            .split('\n')
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .collect();
        if clauses.len() < 2 {
            return None;
        }

        let mut steps: Vec<ProceduralStepDto> = Vec::new();
        let mut last_item: Option<String> = None;
        let mut last_qty: Option<u32> = None;
        let mut matched_clauses = 0usize;

        for clause in clauses {
            let toks: Vec<&str> = clause.split_whitespace().collect();
            let c_qty = self.extract_quantity(clause, &toks);
            let c_item = self.extract_item(clause);
            let c_coords = self.extract_coords(&toks);

            if clause.contains("come here")
                || clause.contains("come to me")
                || clause.contains("come over")
                || clause.contains("over here")
                || clause == "come"
            {
                steps.push(ProceduralStepDto {
                    action: "move_to_player".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                matched_clauses += 1;
            } else if clause.contains("follow") {
                steps.push(ProceduralStepDto {
                    action: "follow".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                matched_clauses += 1;
            } else if clause.contains("guard") || clause.contains("protect") {
                steps.push(ProceduralStepDto {
                    action: "guard".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                matched_clauses += 1;
            } else if let Some(bp) = c_coords {
                steps.push(ProceduralStepDto {
                    action: "move_to".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: Some(bp.x as f64 + 0.5),
                    y: Some(bp.y as f64),
                    z: Some(bp.z as f64 + 0.5),
                    radius: None,
                });
                matched_clauses += 1;
            } else if clause.contains("mine")
                || clause.contains("chop")
                || clause.contains("gather")
                || clause.contains("cut ")
                || clause.contains("dig")
            {
                let item = c_item.clone().unwrap_or_else(|| {
                    if clause.contains("chop") || clause.contains("wood") || clause.contains("log") {
                        "minecraft:oak_log".into()
                    } else {
                        "minecraft:iron_ore".into()
                    }
                });
                let qty = c_qty.unwrap_or(4);
                last_item = Some(item.clone());
                last_qty = Some(qty);
                steps.push(ProceduralStepDto {
                    action: "gather_block".into(),
                    target: None,
                    item: Some(item),
                    qty: Some(qty),
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                matched_clauses += 1;
            } else if clause.contains("craft") || clause.contains("make ") || clause.contains("smelt") {
                let item = c_item
                    .clone()
                    .or_else(|| last_item.clone())
                    .unwrap_or_else(|| "minecraft:oak_planks".into());
                let qty = c_qty.or(last_qty).unwrap_or(4);
                last_item = Some(item.clone());
                last_qty = Some(qty);
                steps.push(ProceduralStepDto {
                    action: "craft".into(),
                    target: None,
                    item: Some(item),
                    qty: Some(qty),
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                matched_clauses += 1;
            } else if toks.iter().any(|&t| t == "drop" || t == "toss")
                || clause.contains("give me")
                || clause.contains("bring them")
                || clause.contains("bring it")
                || clause.contains("bring me")
                || clause.contains("hand me")
            {
                let item = c_item.clone().or_else(|| last_item.clone());
                let qty = c_qty.or(last_qty).unwrap_or(16);
                steps.push(ProceduralStepDto {
                    action: "move_to_player".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                steps.push(ProceduralStepDto {
                    action: "drop_to_player".into(),
                    target: None,
                    item,
                    qty: Some(qty),
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                matched_clauses += 1;
            } else if clause.contains("attack") || clause.contains("kill") || clause.contains("hunt") {
                steps.push(ProceduralStepDto {
                    action: "attack_hostiles".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: None,
                    y: None,
                    z: None,
                    radius: Some(c_qty.unwrap_or(14)),
                });
                matched_clauses += 1;
            } else if clause.contains("explore") || clause.contains("scout") || clause.contains("patrol") {
                steps.push(ProceduralStepDto {
                    action: "explore".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: None,
                    y: None,
                    z: None,
                    radius: Some(c_qty.unwrap_or(18).clamp(6, 64)),
                });
                matched_clauses += 1;
            } else if (clause.contains("sort") || clause.contains("organize"))
                && (clause.contains("chest") || clause.contains("storage"))
            {
                steps.push(ProceduralStepDto {
                    action: "sort_storage".into(),
                    target: None,
                    item: None,
                    qty: None,
                    x: None,
                    y: None,
                    z: None,
                    radius: None,
                });
                matched_clauses += 1;
            }
        }

        if matched_clauses < 2 || steps.len() < 2 {
            return None;
        }

        let summary_desc: Vec<String> = steps
            .iter()
            .map(|s| match s.action.as_str() {
                "move_to_player" => "walk over to you".into(),
                "move_to" => format!(
                    "walk to ({:.0}, {:.0}, {:.0})",
                    s.x.unwrap_or(0.0),
                    s.y.unwrap_or(64.0),
                    s.z.unwrap_or(0.0)
                ),
                "follow" => "follow beside you".into(),
                "guard" => "guard the area".into(),
                "gather_block" => format!(
                    "gather {}x {}",
                    s.qty.unwrap_or(4),
                    s.item
                        .as_deref()
                        .unwrap_or("oak_log")
                        .split(':')
                        .next_back()
                        .unwrap_or("resources")
                        .replace('_', " ")
                ),
                "craft" => format!(
                    "craft {}x {}",
                    s.qty.unwrap_or(4),
                    s.item
                        .as_deref()
                        .unwrap_or("oak_planks")
                        .split(':')
                        .next_back()
                        .unwrap_or("items")
                        .replace('_', " ")
                ),
                "drop_to_player" => "hand over the items".into(),
                "sort_storage" => "sort base chests".into(),
                _ => s.action.clone(),
            })
            .collect();

        Some(ParsedIntent {
            intent: IntentKind::ProceduralPlan {
                summary: raw.to_string(),
                steps,
                reply: format!("On it — lining up a multi-step plan: {}.", summary_desc.join(" → ")),
            },
            confidence: 0.93,
            target_bot: target_bot.clone(),
            raw_text: raw.to_string(),
            trace_tags: vec!["procedural".into(), "multi_step".into()],
        })
    }
}
