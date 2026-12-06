use myriad_wire::BlockPos;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    Greeting,
    PauseBot,
    ResumeBot,
    StatusReport,
    ApproveAction { approval_id: String, approved: bool },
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
        Self::new(&["Kyro".into(), "Kingo".into()])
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
            ("minecraft:iron_ingot".into(), vec!["iron", "iron ingot", "iron ingots"].into_iter().map(String::from).collect()),
            ("minecraft:coal".into(), vec!["coal", "fuel"].into_iter().map(String::from).collect()),
            ("minecraft:cobblestone".into(), vec!["cobble", "cobblestone"].into_iter().map(String::from).collect()),
            ("minecraft:oak_log".into(), vec!["wood", "logs", "oak log"].into_iter().map(String::from).collect()),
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
        for (id, _) in entries {
            let short = id.split(':').nth(1).unwrap_or(id).replace(['_', '.'], " ");
            if !self.known_items.iter().any(|(k, _)| k == id) {
                self.known_items
                    .push((id.clone(), vec![short, id.clone()]));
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

        // 3. Pause / Resume / Status
        if cleaned.starts_with("pause") || cleaned.contains("stop working") || cleaned.contains("halt") {
            return ParsedIntent {
                intent: IntentKind::PauseBot,
                confidence: 0.95,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["control".into()],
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
        if cleaned == "status" || cleaned.contains("what are you doing") || cleaned.contains("bot status") {
            return ParsedIntent {
                intent: IntentKind::StatusReport,
                confidence: 0.95,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["status".into()],
            };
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

        // 5. Redstone & Schematics (checked before SortStorage so "item sorter" never triggers chest-sort)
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

        // 7. Keep in stock / Autopilot thresholds & Crafting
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
                    item: item.unwrap_or_else(|| "gt:lv_circuit".into()),
                    qty: qty.unwrap_or(1),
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

        // 8. Bring / Deliver items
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

        // 9. Mine / Quarry
        if cleaned.contains("quarry") || cleaned.contains("excavate") {
            return ParsedIntent {
                intent: IntentKind::QuarryArea { depth_y: -54 },
                confidence: 0.92,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["mining".into(), "quarry".into()],
            };
        }
        if cleaned.contains("mine") || cleaned.contains("dig") {
            return ParsedIntent {
                intent: IntentKind::MineResource {
                    item: item.unwrap_or_else(|| "minecraft:diamond_ore".into()),
                    qty: qty.unwrap_or(64),
                },
                confidence: 0.91,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["mining".into()],
            };
        }

        // 10. Farm / Villager / Follow / Guard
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
        if cleaned.contains("follow me")
            || cleaned.contains("come here")
            || cleaned.contains("come to me")
            || cleaned.contains("come over")
            || cleaned.contains("over here")
            || cleaned.contains("walk here")
            || tokens.iter().any(|t| *t == "come")
        {
            return ParsedIntent {
                intent: IntentKind::FollowPlayer,
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["concierge".into()],
            };
        }
        if cleaned.contains("guard me") || cleaned.contains("protect me") {
            return ParsedIntent {
                intent: IntentKind::GuardPlayer,
                confidence: 0.94,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["combat".into()],
            };
        }
        if tokens.iter().any(|t| {
            matches!(
                t.trim_matches(|c: char| !c.is_alphanumeric()),
                "hi" | "hii" | "hiii" | "hello" | "hey" | "yo" | "sup" | "greetings"
            )
        }) {
            return ParsedIntent {
                intent: IntentKind::Greeting,
                confidence: 0.92,
                target_bot,
                raw_text: raw.to_string(),
                trace_tags: vec!["social".into()],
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
                return Some(n);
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
        let nums: Vec<i32> = tokens.iter().filter_map(|t| t.parse::<i32>().ok()).collect();
        if nums.len() >= 3 {
            let n = nums.len();
            Some(BlockPos::new(nums[n - 3], nums[n - 2], nums[n - 1]))
        } else {
            None
        }
    }
}
