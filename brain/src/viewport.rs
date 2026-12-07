use crate::engine::ConnectedBotState;
use myriad_nav::VoxelWorldCache;
use myriad_wire::{block_traits, BlockPos, Vec3d};
use std::fmt::Write;

/// Generates a bright, daylight (or readable moonlit night) 480x270 3D voxel terrain &
/// entity perspective SVG POV for bots when native GPU OpenGL frames are unavailable.
pub fn render_synthetic_bot_svg(
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    other_entities: &[(String, Vec3d)],
) -> Vec<u8> {
    render_synthetic_bot_svg_with_env(bot, world, other_entities, true)
}

pub fn render_synthetic_bot_svg_with_env(
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    other_entities: &[(String, Vec3d)],
    is_day: bool,
) -> Vec<u8> {
    let mut svg = String::with_capacity(16384);
    let pitch_offset = (bot.pitch.clamp(-65.0, 65.0) * 1.6) as i32;
    let horizon_y = (135 - pitch_offset).clamp(40, 230);

    let (sky0, sky1, sky2) = if is_day {
        ("#4d94e6", "#8bc2ff", "#cde6ff")
    } else {
        ("#142744", "#24436b", "#3a608a")
    };
    let (g0, g1, g2) = if is_day {
        ("#699b44", "#4b7530", "#2c461c")
    } else {
        ("#365934", "#264026", "#1a2b1c")
    };

    let _ = writeln!(
        svg,
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 480 270' width='480' height='270'>"
    );
    let _ = writeln!(
        svg,
        "<defs>\
        <linearGradient id='sky' x1='0' y1='0' x2='0' y2='1'>\
        <stop offset='0%' stop-color='{}'/><stop offset='68%' stop-color='{}'/><stop offset='100%' stop-color='{}'/>\
        </linearGradient>\
        <linearGradient id='ground' x1='0' y1='0' x2='0' y2='1'>\
        <stop offset='0%' stop-color='{}'/><stop offset='40%' stop-color='{}'/><stop offset='100%' stop-color='{}'/>\
        </linearGradient>\
        </defs>",
        sky0, sky1, sky2, g0, g1, g2
    );
    let _ = writeln!(
        svg,
        "<rect x='0' y='0' width='480' height='{}' fill='url(#sky)'/>",
        horizon_y
    );
    let _ = writeln!(
        svg,
        "<rect x='0' y='{}' width='480' height='{}' fill='url(#ground)'/>",
        horizon_y,
        270 - horizon_y
    );

    // Sun or bright moon in upper sky + crisp horizon haze
    let sun_sx = (((-bot.yaw + 45.0).rem_euclid(360.0)) / 360.0) * 480.0;
    if sun_sx > 30.0 && sun_sx < 450.0 && horizon_y > 65 {
        let (body_fill, body_stroke) = if is_day {
            ("#fef9c3", "#fde047")
        } else {
            ("#e2e8f0", "#cbd5e1")
        };
        let _ = writeln!(
            svg,
            "<rect x='{:.1}' y='36' width='22' height='22' fill='{}' fill-opacity='0.92' stroke='{}' stroke-width='1.5'/>",
            sun_sx - 11.0,
            body_fill,
            body_stroke
        );
    }

    // Subtle distance rings on ground
    for i in 1..=5 {
        let frac = (i as f32) / 5.0;
        let y = horizon_y as f32 + (270 - horizon_y) as f32 * (frac * frac);
        let _ = writeln!(
            svg,
            "<line x1='0' y1='{:.1}' x2='480' y2='{:.1}' stroke='#8cc665' stroke-width='0.8' stroke-opacity='0.35'/>",
            y, y
        );
    }

    let bx = bot.pos.x.floor() as i32;
    let by = bot.pos.y.floor() as i32;
    let bz = bot.pos.z.floor() as i32;
    let yaw_rad = (bot.yaw as f64).to_radians();
    let fwd_x = -yaw_rad.sin();
    let fwd_z = yaw_rad.cos();
    let right_x = -fwd_z;
    let right_z = fwd_x;
    let eye_y = bot.pos.y + 1.62;

    // Collect full 3D voxel columns (by-3..=by+7) across forward view frustum
    struct BlockQuad {
        depth: f64,
        sx: f64,
        sy: f64,
        w: f64,
        h: f64,
        fill: &'static str,
        top_fill: &'static str,
    }

    let mut quads: Vec<BlockQuad> = Vec::with_capacity(260);
    for dz in -18..=18 {
        for dx in -18..=18 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let wx = bx + dx;
            let wz = bz + dz;
            let rel_x = wx as f64 + 0.5 - bot.pos.x;
            let rel_z = wz as f64 + 0.5 - bot.pos.z;
            let depth = rel_x * fwd_x + rel_z * fwd_z;
            if depth < 1.1 || depth > 21.0 {
                continue;
            }
            let side = rel_x * right_x + rel_z * right_z;
            let proj_scale = 260.0 / depth;
            let screen_x = 240.0 + side * proj_scale;
            if screen_x < -40.0 || screen_x > 520.0 {
                continue;
            }

            // Scan vertical column for visible blocks (ground & elevated blocks)
            for wy in (by - 3)..=(by + 7) {
                if let Some(cell) = world.get_block(&bot.dimension, BlockPos::new(wx, wy, wz)) {
                    if (cell.traits & block_traits::AIR) != 0 {
                        continue;
                    }
                    // Skip subterranean solid blocks completely buried under non-air above AND next to bot
                    if wy < by - 1 {
                        let above_air = world
                            .get_block(&bot.dimension, BlockPos::new(wx, wy + 1, wz))
                            .map(|a| (a.traits & block_traits::AIR) != 0 || a.is_water())
                            .unwrap_or(true);
                        if !above_air {
                            continue;
                        }
                    }
                    let (fill, top_fill) = classify_block_colors(&cell.block_id, cell.traits);
                    let block_top_y = (wy as f64) + 1.0;
                    let rel_top_y = block_top_y - eye_y;
                    let sy = (horizon_y as f64) - rel_top_y * proj_scale;
                    let h = proj_scale.clamp(6.0, 96.0);
                    let w = proj_scale.clamp(6.0, 96.0);
                    if sy + h >= 38.0 && sy <= 268.0 {
                        quads.push(BlockQuad {
                            depth,
                            sx: screen_x - w * 0.5,
                            sy,
                            w,
                            h,
                            fill,
                            top_fill,
                        });
                    }
                }
            }
        }
    }

    quads.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));
    for q in quads.into_iter().take(240) {
        let top_h = (q.h * 0.28).clamp(2.0, 14.0);
        let _ = writeln!(
            svg,
            "<rect x='{:.1}' y='{:.1}' width='{:.1}' height='{:.1}' fill='{}' stroke='#1e293b' stroke-opacity='0.35' stroke-width='0.7'/>\
             <rect x='{:.1}' y='{:.1}' width='{:.1}' height='{:.1}' fill='{}' fill-opacity='0.95'/>",
            q.sx,
            q.sy + top_h * 0.5,
            q.w,
            q.h,
            q.fill,
            q.sx,
            q.sy,
            q.w,
            top_h,
            q.top_fill
        );
    }

    // Draw other online bots / human players inside field of view with nametags
    for (ent_name, ent_pos) in other_entities {
        if ent_name.eq_ignore_ascii_case(&bot.bot_name) {
            continue;
        }
        let rx = ent_pos.x - bot.pos.x;
        let rz = ent_pos.z - bot.pos.z;
        let depth = rx * fwd_x + rz * fwd_z;
        if depth < 0.8 || depth > 40.0 {
            continue;
        }
        let side = rx * right_x + rz * right_z;
        let proj = 260.0 / depth;
        let sx = 240.0 + side * proj;
        if !(18.0..=462.0).contains(&sx) {
            continue;
        }
        let body_h = (1.8 * proj).clamp(16.0, 140.0);
        let body_w = (0.65 * proj).clamp(8.0, 52.0);
        let head_s = body_w * 0.72;
        let feet_sy = (horizon_y as f64) - (ent_pos.y - eye_y) * proj;
        let top_sy = feet_sy - body_h;
        let dist = ((rx * rx) + (rz * rz)).sqrt();
        let safe_name = escape_xml(ent_name);
        let _ = writeln!(
            svg,
            "<rect x='{:.1}' y='{:.1}' width='{:.1}' height='{:.1}' rx='2' fill='#0ea5e9' stroke='#0f172a' stroke-width='1'/>\
             <rect x='{:.1}' y='{:.1}' width='{:.1}' height='{:.1}' rx='2' fill='#fde68a' stroke='#0f172a' stroke-width='1'/>\
             <rect x='{:.1}' y='{:.1}' width='84' height='14' rx='3' fill='#0f172a' fill-opacity='0.78'/>\
             <text x='{:.1}' y='{:.1}' text-anchor='middle' fill='#f8fafc' font-family='monospace' font-size='9'>{} ({:.0}m)</text>",
            sx - body_w * 0.5,
            top_sy + head_s,
            body_w,
            (body_h - head_s).max(6.0),
            sx - head_s * 0.5,
            top_sy,
            head_s,
            head_s,
            sx - 42.0,
            top_sy - 18.0,
            sx,
            top_sy - 8.0,
            safe_name,
            dist
        );
    }

    // Waypoint target marker in view
    if let Some(next_wp) = bot.active_waypoints.first() {
        let rx = next_wp.pos.x as f64 + 0.5 - bot.pos.x;
        let rz = next_wp.pos.z as f64 + 0.5 - bot.pos.z;
        let depth = (rx * fwd_x + rz * fwd_z).max(0.8);
        let side = rx * right_x + rz * right_z;
        let sx = (240.0 + (side / depth) * 260.0).clamp(24.0, 456.0);
        let sy = (horizon_y as f64 - ((next_wp.pos.y as f64 + 0.5 - eye_y) / depth) * 260.0)
            .clamp(48.0, 230.0);
        let _ = writeln!(
            svg,
            "<circle cx='{:.1}' cy='{:.1}' r='8' fill='none' stroke='#f59e0b' stroke-width='2.5'/>\
             <circle cx='{:.1}' cy='{:.1}' r='2.5' fill='#fef3c7'/>",
            sx, sy, sx, sy
        );
    }

    // Subtle crisp crosshair
    let _ = writeln!(
        svg,
        "<line x1='233' y1='135' x2='247' y2='135' stroke='#ffffff' stroke-opacity='0.88' stroke-width='1.5'/>\
         <line x1='240' y1='128' x2='240' y2='142' stroke='#ffffff' stroke-opacity='0.88' stroke-width='1.5'/>"
    );

    // Top telemetry + compass HUD
    let task_text = escape_xml(bot.active_task.as_deref().unwrap_or("Ready in Community"));
    let name_text = escape_xml(&bot.bot_name);
    let facing = compass_label(bot.yaw);
    let _ = writeln!(
        svg,
        "<rect x='10' y='8' width='460' height='36' rx='6' fill='#0d1117' fill-opacity='0.78' stroke='#334155'/>\
         <text x='20' y='23' fill='#38bdf8' font-family='monospace' font-size='11.5' font-weight='bold'>{} · {} · Facing {} ({:.0}°)</text>\
         <rect x='338' y='13' width='124' height='16' rx='4' fill='#1e293b' stroke='#475569'/>\
         <text x='400' y='24' text-anchor='middle' fill='#bae6fd' font-family='monospace' font-size='8.5'>VOXEL TERRAIN POV</text>\
         <text x='20' y='37' fill='#cbd5e1' font-family='monospace' font-size='9.5'>XYZ ({:.1}, {:.1}, {:.1}) · {}</text>",
        name_text,
        escape_xml(&bot.role.preset_name),
        facing,
        bot.yaw.rem_euclid(360.0),
        bot.pos.x,
        bot.pos.y,
        bot.pos.z,
        task_text
    );

    // Bottom health + hunger strip
    let hp_pct = (bot.health / 20.0).clamp(0.0, 1.0) * 120.0;
    let food_pct = ((bot.food as f32) / 20.0).clamp(0.0, 1.0) * 90.0;
    let _ = writeln!(
        svg,
        "<rect x='38' y='236' width='404' height='26' rx='6' fill='#0d1117' fill-opacity='0.84' stroke='#334155'/>\
         <rect x='50' y='243' width='120' height='6' rx='2' fill='#1e293b'/>\
         <rect x='50' y='243' width='{:.0}' height='6' rx='2' fill='#22c55e'/>\
         <rect x='180' y='243' width='90' height='6' rx='2' fill='#1e293b'/>\
         <rect x='180' y='243' width='{:.0}' height='6' rx='2' fill='#f59e0b'/>\
         <text x='282' y='249' fill='#e2e8f0' font-family='monospace' font-size='9'>HP {:.0}/20 · Food {}/20</text>\
         <text x='50' y='258' fill='#94a3b8' font-family='monospace' font-size='8.5'>Role: {} · Inv Slots Used: {}</text>",
        hp_pct,
        food_pct,
        bot.health,
        bot.food,
        escape_xml(&bot.role.preset_name),
        bot.slots.len()
    );

    let _ = writeln!(svg, "</svg>");
    svg.into_bytes()
}

fn classify_block_colors(block_id: &str, traits: u32) -> (&'static str, &'static str) {
    let id = block_id.to_ascii_lowercase();
    if id.contains("grass_block") {
        ("#6b4c32", "#5ea838")
    } else if id.contains("dirt") || id.contains("podzol") {
        ("#6b4c32", "#866043")
    } else if id.contains("oak_log") || id.contains("_log") || id.contains("_stem") {
        ("#5c4028", "#a8875a")
    } else if id.contains("leaves") {
        ("#357a29", "#4ca338")
    } else if id.contains("planks") {
        ("#9b7345", "#be925b")
    } else if id.contains("water") || (traits & block_traits::LIQUID_WATER) != 0 {
        ("#2563eb", "#60a5fa")
    } else if id.contains("sand") {
        ("#d8c88c", "#ede0a6")
    } else if id.contains("snow") || id.contains("ice") {
        ("#cbd5e1", "#f8fafc")
    } else if id.contains("diamond_ore") {
        ("#64748b", "#38bdf8")
    } else if id.contains("iron_ore") || id.contains("gold_ore") {
        ("#64748b", "#e2a46b")
    } else if id.contains("coal_ore") {
        ("#475569", "#1e293b")
    } else if (traits & block_traits::CONTAINER) != 0 || id.contains("chest") || id.contains("barrel") {
        ("#925e2a", "#d99b43")
    } else if id.contains("torch") || id.contains("lantern") {
        ("#d97706", "#fef08a")
    } else if (traits & block_traits::HAZARD_LAVA) != 0 || id.contains("lava") {
        ("#ea580c", "#fb923c")
    } else if (traits & block_traits::ORE_FORTUNE) != 0 {
        ("#0284c7", "#38bdf8")
    } else {
        ("#64748b", "#94a3b8")
    }
}

fn compass_label(yaw: f32) -> &'static str {
    let norm = yaw.rem_euclid(360.0);
    if norm < 22.5 || norm >= 337.5 {
        "S"
    } else if norm < 67.5 {
        "SW"
    } else if norm < 112.5 {
        "W"
    } else if norm < 157.5 {
        "NW"
    } else if norm < 202.5 {
        "N"
    } else if norm < 247.5 {
        "NE"
    } else if norm < 292.5 {
        "E"
    } else {
        "SE"
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
        .replace('"', "&quot;")
}
