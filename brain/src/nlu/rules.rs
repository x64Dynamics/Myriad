use super::procedural::parse_procedural_chain;
use super::{IntentKind, OfflineNlu, ParsedIntent};
use myriad_wire::{BlockPos, Vec3d};

fn collapse_max_two(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev = '\0';
    let mut run = 0u8;
    for ch in s.chars() {
        if ch == prev {
            run = run.saturating_add(1);
            if run <= 2 {
                out.push(ch);
            }
        } else {
            prev = ch;
            run = 1;
            out.push(ch);
        }
    }
    out
}

fn collapse_all_repeats(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev = '\0';
    for ch in s.chars() {
        if ch != prev {
            prev = ch;
            out.push(ch);
        }
    }
    out
}

pub fn parse_rules(nlu: &OfflineNlu, raw: &str) -> ParsedIntent {
    let base_cleaned = raw
        .trim()
        .trim_start_matches("!myriad ")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    let cleaned = collapse_max_two(&base_cleaned);
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();

    let target_bot = extract_target_bot(nlu, &cleaned, &tokens);
    let qty = extract_quantity(&cleaned, &tokens);
    let item = extract_item(nlu, &cleaned);
    let coords = extract_coords(&tokens);

    if let Some(first) = tokens.first().copied() {
        if first == "approve" || first == "deny" || first == "reject" {
            let approved = first == "approve";
            let approval_id = tokens
                .get(1)
                .map(|s| (*s).trim_start_matches('#').to_string())
                .unwrap_or_else(|| "all".to_string());
            return make_intent(IntentKind::ApproveAction { approval_id, approved }, 0.99, None, raw, &["safety", "approval"]);
        }
    }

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
        return make_intent(IntentKind::CollectPlayerLoot, 0.96, target_bot, raw, &["cnp", "loot_pickup"]);
    }

    if cleaned.contains("rescue") || cleaned.contains("gravestone") || cleaned.contains("died") {
        let fallen = target_bot.clone().unwrap_or_else(|| "Kyro".to_string());
        return make_intent(IntentKind::RescueTeammate { bot_name: fallen }, 0.93, None, raw, &["combat", "rescue"]);
    }

    if cleaned.starts_with("pause") || cleaned.contains("stop working") || cleaned.contains("halt") {
        return make_intent(IntentKind::PauseBot, 0.95, target_bot, raw, &["control"]);
    }
    let first_sq = tokens.first().map(|t| collapse_all_repeats(t)).unwrap_or_default();
    if cleaned == "stop"
        || first_sq == "stop"
        || cleaned.starts_with("stop ")
        || cleaned.contains("cancel")
        || cleaned.contains("stand down")
        || cleaned.contains("wait here")
        || cleaned.contains("nevermind")
        || cleaned.contains("stay there")
    {
        return make_intent(IntentKind::StopTask, 0.94, target_bot, raw, &["control", "stop"]);
    }
    if cleaned.starts_with("resume") || cleaned.contains("back to work") || cleaned.contains("continue") {
        return make_intent(IntentKind::ResumeBot, 0.95, target_bot, raw, &["control"]);
    }
    if cleaned == "status"
        || cleaned.contains("what are you doing")
        || cleaned.contains("bot status")
        || cleaned.contains("where are you")
        || cleaned.contains("what do you have")
    {
        return make_intent(IntentKind::StatusReport, 0.95, target_bot, raw, &["status"]);
    }

    if let Some(chain) = parse_procedural_chain(nlu, raw, &cleaned, &target_bot) {
        return chain;
    }

    if cleaned.contains("compare strateg")
        || cleaned.contains("best way to get")
        || cleaned.contains("how should we get")
        || cleaned.contains("strategies for")
    {
        return make_intent(
            IntentKind::CompareStrategies { item: item.unwrap_or_else(|| "minecraft:iron_ingot".into()) },
            0.94,
            target_bot,
            raw,
            &["strategy"],
        );
    }

    if cleaned.contains("diagnose") || cleaned.contains("why did") || cleaned.contains("clogged") || cleaned.contains("broken redstone") {
        return make_intent(IntentKind::DiagnoseRedstone { origin: coords }, 0.92, target_bot, raw, &["redstone", "diagnose"]);
    }
    if cleaned.contains(".schem") || cleaned.contains(".litematic") || (cleaned.contains("build") && cleaned.contains("schematic")) {
        let name = tokens
            .iter()
            .find(|t| t.ends_with(".schem") || t.ends_with(".litematic") || t.ends_with(".nbt"))
            .map(|s| (*s).to_string())
            .unwrap_or_else(|| "default.schem".to_string());
        return make_intent(IntentKind::BuildSchematic { name, origin: coords }, 0.94, target_bot, raw, &["redstone", "schematic"]);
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
        return make_intent(
            IntentKind::WireRedstone { circuit: circuit.into(), count: qty.unwrap_or(8) },
            0.91,
            target_bot,
            raw,
            &["redstone", "wire"],
        );
    }

    if tokens.iter().any(|&t| t == "sort" || t == "organize" || t == "tidy")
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
        return make_intent(IntentKind::SortStorage { mode: mode.into() }, 0.95, target_bot, raw, &["qol", "sort"]);
    }
    if cleaned.contains("split") && (cleaned.contains("furnace") || cleaned.contains("smelt") || cleaned.contains("evenly")) {
        return make_intent(
            IntentKind::SplitFurnaces { item: item.unwrap_or_else(|| "minecraft:coal".into()) },
            0.93,
            target_bot,
            raw,
            &["qol", "split"],
        );
    }

    if cleaned.contains("follow me") || cleaned.contains("follow ") || cleaned == "follow" {
        return make_intent(IntentKind::FollowPlayer, 0.94, target_bot, raw, &["concierge", "follow"]);
    }
    if cleaned.contains("guard me") || cleaned.contains("protect me") || cleaned.contains("watch my back") {
        return make_intent(IntentKind::GuardPlayer, 0.94, target_bot, raw, &["combat", "guard"]);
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
        return make_intent(IntentKind::ComeToPlayer, 0.95, target_bot, raw, &["navigation", "come_here"]);
    }
    if let Some(c) = coords {
        if cleaned.contains("go") || cleaned.contains("walk") || cleaned.contains("head") || cleaned.contains("move")
            || cleaned.contains("run") || cleaned.contains("travel") || cleaned.contains("fly") || cleaned.contains("glide")
            || cleaned.contains("soar") || cleaned.contains("elytra") || cleaned.contains("wings") || cleaned.contains("rocket")
        {
            return make_intent(
                IntentKind::GoToCoords {
                    pos: Vec3d::new(c.x as f64 + 0.5, c.y as f64, c.z as f64 + 0.5),
                    label: format!("({}, {}, {})", c.x, c.y, c.z),
                },
                0.95,
                target_bot,
                raw,
                &["navigation", "coords"],
            );
        }
    }
    if cleaned.contains("explore") || cleaned.contains("scout") || cleaned.contains("look around") || cleaned.contains("wander") || cleaned.contains("patrol") {
        let dir = ["north", "south", "east", "west"].iter().find(|d| cleaned.contains(**d)).map(|d| (*d).to_string());
        return make_intent(IntentKind::ExploreArea { radius: qty.unwrap_or(18).clamp(6, 64), direction: dir }, 0.91, target_bot, raw, &["explore"]);
    }

    if cleaned.contains("drop") || cleaned.contains("give me") || cleaned.contains("hand me") || cleaned.contains("toss me") {
        return make_intent(IntentKind::DropItems { item, qty }, 0.90, target_bot, raw, &["courier", "drop"]);
    }
    if cleaned.contains("keep") && (cleaned.contains("stock") || cleaned.contains("stocked") || cleaned.contains("buffer")) {
        return make_intent(
            IntentKind::MaintainStock { item: item.unwrap_or_else(|| "gt:steel_ingot".into()), qty: qty.unwrap_or(64) },
            0.94,
            target_bot,
            raw,
            &["modpack", "stock"],
        );
    }
    if cleaned.contains("craft") || cleaned.contains("make me") || cleaned.contains("smelt") {
        return make_intent(
            IntentKind::CraftItem { item: item.unwrap_or_else(|| "minecraft:torch".into()), qty: qty.unwrap_or(4) },
            0.91,
            target_bot,
            raw,
            &["modpack", "craft"],
        );
    }
    if cleaned.contains("balance") && (cleaned.contains("factory") || cleaned.contains("power") || cleaned.contains("machine") || cleaned.contains("line")) {
        return make_intent(IntentKind::BalanceFactory, 0.92, target_bot, raw, &["factory"]);
    }
    if cleaned.contains("bring me") || cleaned.contains("get me") || cleaned.contains("restock") || cleaned.contains("deliver") {
        return make_intent(
            IntentKind::BringItems { item: item.unwrap_or_else(|| "minecraft:torch".into()), qty: qty.unwrap_or(64) },
            0.93,
            target_bot,
            raw,
            &["courier"],
        );
    }
    if cleaned.contains("kill") || cleaned.contains("attack") || cleaned.contains("hunt") || cleaned.contains("hostile") || cleaned.contains("zombie") || cleaned.contains("skeleton") {
        return make_intent(IntentKind::HuntHostiles { radius: qty.unwrap_or(14) }, 0.91, target_bot, raw, &["combat"]);
    }
    if cleaned.contains("quarry") || cleaned.contains("excavate") {
        return make_intent(IntentKind::QuarryArea { depth_y: -54 }, 0.92, target_bot, raw, &["mining", "quarry"]);
    }
    if cleaned.contains("mine") || cleaned.contains("dig") || cleaned.contains("chop") || cleaned.contains("gather") || cleaned.contains("cut ") || cleaned.contains("get some") {
        let default_res = if cleaned.contains("chop") || cleaned.contains("tree") || cleaned.contains("wood") || cleaned.contains("log") {
            "minecraft:oak_log"
        } else {
            "minecraft:iron_ore"
        };
        return make_intent(
            IntentKind::MineResource { item: item.unwrap_or_else(|| default_res.into()), qty: qty.unwrap_or(6) },
            0.91,
            target_bot,
            raw,
            &["mining", "gather"],
        );
    }
    if cleaned.contains("harvest") || cleaned.contains("replant") || cleaned.contains("breed") || cleaned.contains("farm") {
        return make_intent(IntentKind::HarvestFarm { crop: item }, 0.90, target_bot, raw, &["farming"]);
    }
    if cleaned.contains("villager") || cleaned.contains("mending") || cleaned.contains("lectern") {
        return make_intent(
            IntentKind::RollVillager {
                enchantment: if cleaned.contains("unbreaking") { "minecraft:unbreaking".into() } else { "minecraft:mending".into() },
                min_level: 1,
            },
            0.92,
            target_bot,
            raw,
            &["villager"],
        );
    }

    if cleaned == "help"
        || cleaned == "commands"
        || cleaned.starts_with("help ")
        || cleaned.contains("help me")
        || cleaned.contains("what can you do")
    {
        return make_intent(IntentKind::HelpOrUnknown { raw: raw.to_string() }, 0.96, target_bot, raw, &["help"]);
    }

    let is_greeting = tokens.iter().any(|t| {
        let stripped = t.trim_matches(|c: char| !c.is_alphanumeric());
        let norm = collapse_all_repeats(stripped);
        matches!(
            norm.as_str(),
            "hi" | "hey" | "helo" | "yo" | "sup" | "morning" | "evening" | "thanks" | "thank" | "ty" | "gg" | "nice"
        )
    });
    let is_question = cleaned.ends_with('?') || cleaned.contains("how are you") || cleaned.contains("what's up")
        || cleaned.contains("whats up") || cleaned.contains("who are you") || cleaned.contains("can you") || is_greeting;
    if is_question || tokens.len() <= 8 {
        return make_intent(
            IntentKind::ChatConversation {
                message: raw.to_string(),
                kind: if is_greeting { "greeting".into() } else { "social".into() },
            },
            if is_greeting { 0.85 } else { 0.35 },
            target_bot,
            raw,
            &["chat"],
        );
    }

    make_intent(IntentKind::HelpOrUnknown { raw: raw.to_string() }, 0.20, target_bot, raw, &["unknown"])
}

fn make_intent(intent: IntentKind, confidence: f32, target_bot: Option<String>, raw: &str, tags: &[&str]) -> ParsedIntent {
    ParsedIntent {
        intent,
        confidence,
        target_bot,
        raw_text: raw.to_string(),
        trace_tags: tags.iter().map(|s| (*s).to_string()).collect(),
    }
}

pub(crate) fn extract_target_bot(nlu: &OfflineNlu, cleaned: &str, tokens: &[&str]) -> Option<String> {
    for bot in &nlu.known_bots {
        let bl = bot.to_ascii_lowercase();
        if tokens.iter().any(|t| t.trim_matches(|c: char| !c.is_alphanumeric()) == bl) || cleaned.starts_with(&bl) {
            return Some(bot.clone());
        }
    }
    None
}

pub fn extract_quantity(cleaned: &str, tokens: &[&str]) -> Option<u32> {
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

pub fn extract_item(nlu: &OfflineNlu, cleaned: &str) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for (id, aliases) in &nlu.known_items {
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

pub fn extract_coords(tokens: &[&str]) -> Option<BlockPos> {
    let nums: Vec<i32> = tokens
        .iter()
        .filter_map(|t| {
            let clean = t.trim_matches(|c: char| matches!(c, ',' | '(' | ')' | 'x' | 'y' | 'z' | '='));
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
