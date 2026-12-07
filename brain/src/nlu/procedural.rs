use super::rules::{extract_coords, extract_item, extract_quantity};
use super::{IntentKind, OfflineNlu, ParsedIntent};
use crate::bridges::llm_client::ProceduralStepDto;

pub fn parse_procedural_chain(
    nlu: &OfflineNlu,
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
        let c_qty = extract_quantity(clause, &toks);
        let c_item = extract_item(nlu, clause);
        let c_coords = extract_coords(&toks);

        if clause.contains("come here")
            || clause.contains("come to me")
            || clause.contains("come over")
            || clause.contains("over here")
            || clause == "come"
        {
            steps.push(step_dto("move_to_player", None, None, None, None));
            matched_clauses += 1;
        } else if clause.contains("follow") {
            steps.push(step_dto("follow", None, None, None, None));
            matched_clauses += 1;
        } else if clause.contains("guard") || clause.contains("protect") {
            steps.push(step_dto("guard", None, None, None, None));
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
            steps.push(step_dto("gather_block", None, Some(item), Some(qty), None));
            matched_clauses += 1;
        } else if clause.contains("craft") || clause.contains("make ") || clause.contains("smelt") {
            let item = c_item
                .clone()
                .or_else(|| last_item.clone())
                .unwrap_or_else(|| "minecraft:oak_planks".into());
            let qty = c_qty.or(last_qty).unwrap_or(4);
            last_item = Some(item.clone());
            last_qty = Some(qty);
            steps.push(step_dto("craft", None, Some(item), Some(qty), None));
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
            steps.push(step_dto("move_to_player", None, None, None, None));
            steps.push(step_dto("drop_to_player", None, item, Some(qty), None));
            matched_clauses += 1;
        } else if clause.contains("attack") || clause.contains("kill") || clause.contains("hunt") {
            steps.push(step_dto("attack_hostiles", None, None, None, Some(c_qty.unwrap_or(14))));
            matched_clauses += 1;
        } else if clause.contains("explore") || clause.contains("scout") || clause.contains("patrol") {
            steps.push(step_dto("explore", None, None, None, Some(c_qty.unwrap_or(18).clamp(6, 64))));
            matched_clauses += 1;
        } else if (clause.contains("sort") || clause.contains("organize"))
            && (clause.contains("chest") || clause.contains("storage"))
        {
            steps.push(step_dto("sort_storage", None, None, None, None));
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
            "move_to" => format!("walk to ({:.0}, {:.0}, {:.0})", s.x.unwrap_or(0.0), s.y.unwrap_or(64.0), s.z.unwrap_or(0.0)),
            "follow" => "follow beside you".into(),
            "guard" => "guard the area".into(),
            "gather_block" => format!(
                "gather {}x {}",
                s.qty.unwrap_or(4),
                s.item.as_deref().unwrap_or("oak_log").split(':').next_back().unwrap_or("resources").replace('_', " ")
            ),
            "craft" => format!(
                "craft {}x {}",
                s.qty.unwrap_or(4),
                s.item.as_deref().unwrap_or("oak_planks").split(':').next_back().unwrap_or("items").replace('_', " ")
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
            reply: format!("On it - lining up a multi-step plan: {}.", summary_desc.join(" -> ")),
        },
        confidence: 0.93,
        target_bot: target_bot.clone(),
        raw_text: raw.to_string(),
        trace_tags: vec!["procedural".into(), "multi_step".into()],
    })
}

fn step_dto(
    action: &str,
    target: Option<String>,
    item: Option<String>,
    qty: Option<u32>,
    radius: Option<u32>,
) -> ProceduralStepDto {
    ProceduralStepDto {
        action: action.into(),
        target,
        item,
        qty,
        x: None,
        y: None,
        z: None,
        radius,
    }
}
