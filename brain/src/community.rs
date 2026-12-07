use crate::cnp::{Contract, ContractKind};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotPersona {
    pub name: String,
    pub archetype: String,
    pub traits: Vec<String>,
    pub greeting_style: String,
    pub catchphrase_topics: Vec<String>,
}

impl BotPersona {
    pub fn for_bot(name: &str, role_preset: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower == "kyro" {
            return Self {
                name: name.to_string(),
                archetype: "Trailblazer & Resource Gatherer".into(),
                traits: vec!["curious".into(), "energetic".into(), "helpful".into()],
                greeting_style: "upbeat".into(),
                catchphrase_topics: vec!["timber".into(), "caves".into(), "scouting".into()],
            };
        }
        if lower == "kingo" {
            return Self {
                name: name.to_string(),
                archetype: "Steadfast Miner & Quartermaster".into(),
                traits: vec!["methodical".into(), "dependable".into(), "dry-humor".into()],
                greeting_style: "grounded".into(),
                catchphrase_topics: vec!["ores".into(), "storage".into(), "tools".into()],
            };
        }
        if lower.contains("scout") || role_preset.eq_ignore_ascii_case("scout") {
            return Self {
                name: name.to_string(),
                archetype: "Lookout & Frontier Pathfinder".into(),
                traits: vec!["observant".into(), "brisk".into(), "alert".into()],
                greeting_style: "crisp".into(),
                catchphrase_topics: vec!["horizons".into(), "hostiles".into(), "paths".into()],
            };
        }
        Self {
            name: name.to_string(),
            archetype: format!("Community {}", role_preset),
            traits: vec!["cooperative".into(), "friendly".into()],
            greeting_style: "warm".into(),
            catchphrase_topics: vec!["camp".into(), "supplies".into()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialogueTurn {
    pub sender: String,
    pub text: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotSocialState {
    pub mood: String,
    pub activity: String,
    pub recent_replies: VecDeque<String>,
    pub last_chatter_ms: u64,
}

impl Default for BotSocialState {
    fn default() -> Self {
        Self {
            mood: "ready".into(),
            activity: "Scanning camp & ready to help".into(),
            recent_replies: VecDeque::with_capacity(12),
            last_chatter_ms: 0,
        }
    }
}

impl BotSocialState {
    pub fn record_reply(&mut self, msg: &str, now_ms: u64) {
        if self.recent_replies.len() >= 10 {
            self.recent_replies.pop_front();
        }
        self.recent_replies.push_back(msg.to_string());
        self.last_chatter_ms = now_ms;
    }

    pub fn pick_unique(&mut self, candidates: &[String], seed: u64, now_ms: u64) -> String {
        if candidates.is_empty() {
            return String::new();
        }
        let n = candidates.len();
        let start = (seed as usize) % n;
        for offset in 0..n {
            let cand = &candidates[(start + offset) % n];
            if !self.recent_replies.iter().any(|r| r == cand) {
                self.record_reply(cand, now_ms);
                return cand.clone();
            }
        }
        let chosen = candidates[start].clone();
        self.record_reply(&chosen, now_ms);
        chosen
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityConfig {
    pub backend: String, // "local_procedural" | "ollama" | "openai_compat"
    pub base_url: String,
    pub model: String,
    #[serde(skip_serializing)]
    pub api_key: String,
    pub autonomy_enabled: bool,
    pub chatter_mode: String, // "off" | "natural" | "lively"
}

impl Default for CommunityConfig {
    fn default() -> Self {
        let backend = std::env::var("MYRIAD_LLM_BACKEND")
            .unwrap_or_else(|_| "local_procedural".to_string())
            .to_ascii_lowercase();
        let norm_backend = match backend.as_str() {
            "ollama" => "ollama",
            "openai" | "openai_compat" => "openai_compat",
            _ => "local_procedural",
        };
        let base_url = std::env::var("MYRIAD_LLM_BASE_URL")
            .or_else(|_| std::env::var("OLLAMA_URL"))
            .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
        let model = std::env::var("MYRIAD_LLM_MODEL")
            .or_else(|_| std::env::var("OLLAMA_MODEL"))
            .unwrap_or_else(|_| "qwen2.5:3b".to_string());
        let api_key = std::env::var("MYRIAD_LLM_API_KEY").unwrap_or_default();
        Self {
            backend: norm_backend.to_string(),
            base_url,
            model,
            api_key,
            autonomy_enabled: true,
            chatter_mode: "natural".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConfigPublicView {
    pub backend: String,
    pub base_url: String,
    pub model: String,
    pub api_key_configured: bool,
    pub autonomy_enabled: bool,
    pub chatter_mode: String,
    pub sidecar_connected: bool,
}

pub fn format_contract_ack(
    bot_name: &str,
    contract: &Contract,
    eta_seconds: f32,
    distance_blocks: f32,
    seq: u64,
) -> String {
    let dist_str = format!("{:.0}", distance_blocks.max(1.0));
    let eta_str = format!("{:.0}", eta_seconds.max(1.0));
    match &contract.kind {
        ContractKind::CollectPlayerLoot { player } => match seq % 2 {
            0 => format!(
                "[{}] I'm free! On my way to grab {}'s drops (~{} blocks, ~{}s).",
                bot_name, player, dist_str, eta_str
            ),
            _ => format!(
                "[{}] On my way, {}! Clearing inventory space and heading over (~{} blocks).",
                bot_name, player, dist_str
            ),
        },
        ContractKind::MoveTo { pos, label } => match seq % 3 {
            0 => format!(
                "[{}] Heading over to {} at ({:.0}, {:.0}, {:.0}) — about {} blocks from here.",
                bot_name, label, pos.x, pos.y, pos.z, dist_str
            ),
            1 => format!(
                "[{}] Walking to ({:.0}, {:.0}, {:.0}) now, should be there in ~{}s.",
                bot_name, pos.x, pos.y, pos.z, eta_str
            ),
            _ => format!(
                "[{}] Copy that — moving to {} ({:.0}, {:.0}, {:.0}).",
                bot_name, label, pos.x, pos.y, pos.z
            ),
        },
        ContractKind::FollowPlayer { player } => match seq % 3 {
            0 => format!("[{}] Right behind you, {} — matching your pace.", bot_name, player),
            1 => format!("[{}] Got it, sticking close to {} until you say stop.", bot_name, player),
            _ => format!("[{}] Following {}! Lead the way.", bot_name, player),
        },
        ContractKind::GuardPlayer { player } => match seq % 2 {
            0 => format!("[{}] Weapons up — keeping watch around {} for hostiles.", bot_name, player),
            _ => format!("[{}] I've got your back, {}. Watching the perimeter.", bot_name, player),
        },
        ContractKind::MineResource { item_id, qty } => {
            let short = item_id.split(':').next_back().unwrap_or(item_id).replace('_', " ");
            match seq % 3 {
                0 => format!("[{}] Searching nearby terrain for {}x {} now.", bot_name, qty, short),
                1 => format!("[{}] Grabbing my gear — going out to gather {}x {}.", bot_name, qty, short),
                _ => format!("[{}] Hunting down {}x {} around us now.", bot_name, qty, short),
            }
        }
        ContractKind::ExploreArea { radius, .. } => match seq % 2 {
            0 => format!("[{}] Scouting out {} blocks around camp and mapping terrain.", bot_name, radius),
            _ => format!("[{}] Heading out to explore nearby hills & resources (~{}m radius).", bot_name, radius),
        },
        ContractKind::HuntHostiles { radius } => {
            format!("[{}] Sweeping a {}m radius for hostiles.", bot_name, radius)
        }
        ContractKind::DropItems { player, item, .. } => {
            let what = item
                .as_deref()
                .unwrap_or("spare supplies")
                .split(':')
                .next_back()
                .unwrap_or("items")
                .replace('_', " ");
            format!("[{}] Bringing {} over to {} right now.", bot_name, what, player)
        }
        ContractKind::CraftAndStock { item_id, qty } => {
            let short = item_id.split(':').next_back().unwrap_or(item_id).replace('_', " ");
            format!("[{}] Checking materials to craft {}x {}.", bot_name, qty, short)
        }
        _ => format!("[{}] Taking on '{}' (~{} blocks out).", bot_name, contract.title, dist_str),
    }
}

pub fn format_completion_reply(bot_name: &str, title: &str, seq: u64) -> String {
    match seq % 4 {
        0 => format!("[{}] Finished '{}'. Ready for the next move!", bot_name, title),
        1 => format!("[{}] All set with '{}'!", bot_name, title),
        2 => format!("[{}] Wrapped up '{}' — let me know what you need next.", bot_name, title),
        _ => format!("[{}] Done with '{}'!", bot_name, title),
    }
}

pub fn generate_casual_conversation_candidates(
    bot_name: &str,
    role: &str,
    sender: &str,
    user_text: &str,
    bot_pos: (f64, f64, f64),
    task: Option<&str>,
    health: f32,
    food: u16,
    nearby_summary: &[(String, usize)],
    is_day: bool,
) -> Vec<String> {
    let low = user_text.to_ascii_lowercase();
    let top_near = nearby_summary
        .iter()
        .take(3)
        .map(|(id, cnt)| format!("{}x {}", cnt, id.split(':').next_back().unwrap_or(id).replace('_', " ")))
        .collect::<Vec<_>>();
    let near_phrase = if top_near.is_empty() {
        "open ground".to_string()
    } else {
        top_near.join(", ")
    };
    let time_note = if is_day {
        "Daylight is holding steady"
    } else {
        "Night is settling in, keeping torches handy"
    };

    if low.contains("where are you") || low.contains("coords") || low.contains("location") {
        return vec![
            format!(
                "[{}] I'm standing at ({:.0}, {:.0}, {:.0}) — near {}.",
                bot_name, bot_pos.0, bot_pos.1, bot_pos.2, near_phrase
            ),
            format!(
                "[{}] Over around X={:.0}, Y={:.0}, Z={:.0} ({}). Say 'come here' if you want me to walk over!",
                bot_name,
                bot_pos.0,
                bot_pos.1,
                bot_pos.2,
                task.unwrap_or("idle")
            ),
        ];
    }

    if low.contains("how are you")
        || low.contains("how's it going")
        || low.contains("what's up")
        || low.contains("whats up")
        || low.contains("status")
        || low.contains("what are you doing")
    {
        return vec![
            format!(
                "[{}] Doing well, {}! HP {:.0}/20, food {}/20 at ({:.0},{:.0},{:.0}) — {}.",
                bot_name,
                sender,
                health,
                food,
                bot_pos.0,
                bot_pos.1,
                bot_pos.2,
                task.unwrap_or("taking in the view")
            ),
            format!(
                "[{}] All systems green ({} role). {} — spotting {} nearby.",
                bot_name, role, time_note, near_phrase
            ),
            format!(
                "[{}] Holding down camp near ({:.0},{:.0},{:.0})! Need wood, mining, crafting, or a companion?",
                bot_name, bot_pos.0, bot_pos.1, bot_pos.2
            ),
        ];
    }

    if low.contains("thank") || low.contains("good job") || low.contains("gg") || low.contains("nice") {
        return vec![
            format!("[{}] Anytime, {}! Glad to pitch in.", bot_name, sender),
            format!("[{}] Happy to help — this camp runs better together.", bot_name),
            format!("[{}] You got it! Just call if you need anything else.", bot_name),
        ];
    }

    if low.starts_with("hi")
        || low.starts_with("hey")
        || low.starts_with("hello")
        || low.starts_with("yo")
        || low.contains("morning")
    {
        return vec![
            format!(
                "[{}] Hey {}! I'm near ({:.0}, {:.0}, {:.0}) — want me to come over, gather supplies, or scout?",
                bot_name, sender, bot_pos.0, bot_pos.1, bot_pos.2
            ),
            format!(
                "[{}] Yo {}, good to see you! {} and I'm seeing {}.",
                bot_name, sender, time_note, near_phrase
            ),
            format!(
                "[{}] Hey there, {}! Ready whenever you want to build, mine, or head out exploring.",
                bot_name, sender
            ),
        ];
    }

    vec![
        format!(
            "[{}] Copy that, {}. At ({:.0}, {:.0}, {:.0}) [HP {:.0}/20, {}] — give me coordinates, a resource to mine/craft, or say 'fly to X Y Z'!",
            bot_name,
            sender,
            bot_pos.0,
            bot_pos.1,
            bot_pos.2,
            health,
            task.unwrap_or("ready")
        ),
        format!(
            "[{}] Listening, {}! Spotting {} near ({:.0}, {:.0}, {:.0}) (food {}/20). Need timber, stone, crafting, or an escort?",
            bot_name, sender, near_phrase, bot_pos.0, bot_pos.1, bot_pos.2, food
        ),
        format!(
            "[{}] Gotcha, {} — {} around here ({} role). Say 'come here', 'chop oak logs', 'craft iron pickaxe', or give flight coords!",
            bot_name, sender, near_phrase, role
        ),
    ]
}

pub fn generate_ambient_banter_candidates(
    bot_name: &str,
    role: &str,
    teammate: Option<&str>,
    is_day: bool,
    nearby_summary: &[(String, usize)],
) -> Vec<String> {
    let near_item = nearby_summary
        .first()
        .map(|(id, cnt)| format!("{} ({}x)", id.split(':').next_back().unwrap_or(id).replace('_', " "), cnt))
        .unwrap_or_else(|| "open terrain".to_string());
    let mate = teammate.unwrap_or("everyone");
    if !is_day {
        return vec![
            format!("[{}] Sun's down — keeping torches handy while watching {} near camp.", bot_name, near_item),
            format!("[{}] Dusk settling over camp, {}. Keeping an eye out as {} for mobs.", bot_name, mate, role),
        ];
    }
    vec![
        format!("[{}] Telemetry check: spotting {} around our sector if anyone needs extra supplies.", bot_name, near_item),
        format!("[{}] Perimeter clear from {} perspective — checking trails near {}.", bot_name, role, mate),
        format!("[{}] Noted clusters of {} while patrolling the ridge.", bot_name, near_item),
    ]
}
