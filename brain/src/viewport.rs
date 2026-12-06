use crate::engine::ConnectedBotState;
use myriad_nav::VoxelWorldCache;
use myriad_wire::{block_traits, BlockPos};
use std::fmt::Write;

/// Generates a rich 480x270 first-person synthetic HUD + voxel radar POV (SVG) for
/// headless Protocol / ServerFakePlayer bots when native GPU video frames are unavailable.
pub fn render_synthetic_bot_svg(bot: &ConnectedBotState, world: &VoxelWorldCache) -> Vec<u8> {
    let mut svg = String::with_capacity(8192);
    let pitch_offset = (bot.pitch.clamp(-60.0, 60.0) * 1.4) as i32;
    let horizon_y = (135 - pitch_offset).clamp(45, 225);

    let _ = writeln!(
        svg,
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 480 270' width='480' height='270'>"
    );
    let _ = writeln!(
        svg,
        "<defs>\
        <linearGradient id='sky' x1='0' y1='0' x2='0' y2='1'>\
        <stop offset='0%' stop-color='#0f172a'/><stop offset='100%' stop-color='#1e3a5f'/>\
        </linearGradient>\
        <linearGradient id='ground' x1='0' y1='0' x2='0' y2='1'>\
        <stop offset='0%' stop-color='#16212e'/><stop offset='100%' stop-color='#090d14'/>\
        </linearGradient>\
        </defs>"
    );
    let _ = writeln!(svg, "<rect x='0' y='0' width='480' height='{}' fill='url(#sky)'/>", horizon_y);
    let _ = writeln!(
        svg,
        "<rect x='0' y='{}' width='480' height='{}' fill='url(#ground)'/>",
        horizon_y,
        270 - horizon_y
    );

    // Perspective horizon grid lines
    for i in 1..=6 {
        let frac = (i as f32) / 6.0;
        let y = horizon_y as f32 + (270 - horizon_y) as f32 * (frac * frac);
        let _ = writeln!(
            svg,
            "<line x1='0' y1='{:.1}' x2='480' y2='{:.1}' stroke='#274059' stroke-width='1' stroke-opacity='0.65'/>",
            y, y
        );
    }

    // Project nearby non-air voxel columns in bot forward FOV
    let bx = bot.pos.x.floor() as i32;
    let by = bot.pos.y.floor() as i32;
    let bz = bot.pos.z.floor() as i32;
    let yaw_rad = (bot.yaw as f64).to_radians();
    let fwd_x = -yaw_rad.sin();
    let fwd_z = yaw_rad.cos();
    let right_x = -fwd_z;
    let right_z = fwd_x;

    let mut cubes: Vec<(f64, f64, i32, &str)> = Vec::new();
    for dz in -8..=8 {
        for dx in -8..=8 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let wx = bx + dx;
            let wz = bz + dz;
            let rel_x = wx as f64 + 0.5 - bot.pos.x;
            let rel_z = wz as f64 + 0.5 - bot.pos.z;
            let depth = rel_x * fwd_x + rel_z * fwd_z;
            if depth < 1.2 {
                continue;
            }
            let side = rel_x * right_x + rel_z * right_z;
            let screen_x = 240.0 + (side / depth) * 240.0;
            if !(-30.0..=510.0).contains(&screen_x) {
                continue;
            }
            if let Some(cell) = world.get_block(&bot.dimension, BlockPos::new(wx, by, wz)) {
                if (cell.traits & block_traits::AIR) == 0 && !cell.is_passable() {
                    let color = if cell.is_hazard() {
                        "#f97316"
                    } else if (cell.traits & block_traits::MACHINE) != 0 {
                        "#a855f7"
                    } else if (cell.traits & block_traits::CONTAINER) != 0 {
                        "#eab308"
                    } else if (cell.traits & block_traits::ORE_FORTUNE) != 0 {
                        "#22d3ee"
                    } else {
                        "#475569"
                    };
                    cubes.push((depth, screen_x, 0, color));
                }
            }
        }
    }
    cubes.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (depth, sx, _, color) in cubes.into_iter().take(48) {
        let size = (190.0 / depth).clamp(8.0, 74.0);
        let sy = horizon_y as f64 - size * 0.45;
        let _ = writeln!(
            svg,
            "<rect x='{:.1}' y='{:.1}' width='{:.1}' height='{:.1}' rx='2' fill='{}' fill-opacity='0.85' stroke='#0f172a' stroke-width='1.5'/>",
            sx - size * 0.5,
            sy,
            size,
            size,
            color
        );
    }

    // Waypoint target marker in view
    if let Some(next_wp) = bot.active_waypoints.first() {
        let rx = next_wp.pos.x as f64 + 0.5 - bot.pos.x;
        let rz = next_wp.pos.z as f64 + 0.5 - bot.pos.z;
        let depth = (rx * fwd_x + rz * fwd_z).max(0.8);
        let side = rx * right_x + rz * right_z;
        let sx = (240.0 + (side / depth) * 240.0).clamp(24.0, 456.0);
        let _ = writeln!(
            svg,
            "<circle cx='{:.1}' cy='{}' r='8' fill='none' stroke='#38bdf8' stroke-width='2.5'/>",
            sx, horizon_y
        );
    }

    // Crosshair
    let _ = writeln!(
        svg,
        "<line x1='232' y1='135' x2='248' y2='135' stroke='#e2e8f0' stroke-width='1.5'/>\
         <line x1='240' y1='127' x2='240' y2='143' stroke='#e2e8f0' stroke-width='1.5'/>"
    );

    // Top telemetry HUD
    let task_text = escape_xml(bot.active_task.as_deref().unwrap_or("Idle — Ready for Orders"));
    let name_text = escape_xml(&bot.bot_name);
    let _ = writeln!(
        svg,
        "<rect x='10' y='10' width='460' height='36' rx='6' fill='#020617' fill-opacity='0.78' stroke='#334155'/>\
         <text x='20' y='26' fill='#38bdf8' font-family='monospace' font-size='12' font-weight='bold'>{} [{:?} · {}]</text>\
         <text x='20' y='40' fill='#94a3b8' font-family='monospace' font-size='10'>XYZ ({:.1}, {:.1}, {:.1})  Yaw {:.0}°  Pitch {:.0}°  Task: {}</text>",
        name_text,
        bot.body_kind,
        escape_xml(&bot.role.preset_name),
        bot.pos.x,
        bot.pos.y,
        bot.pos.z,
        bot.yaw,
        bot.pitch,
        task_text
    );

    // Bottom health + hunger + hotbar strip
    let hp_pct = (bot.health / 20.0).clamp(0.0, 1.0) * 140.0;
    let _ = writeln!(
        svg,
        "<rect x='115' y='232' width='250' height='28' rx='5' fill='#020617' fill-opacity='0.82' stroke='#334155'/>\
         <rect x='125' y='238' width='140' height='6' rx='2' fill='#1e293b'/>\
         <rect x='125' y='238' width='{:.0}' height='6' rx='2' fill='#ef4444'/>\
         <text x='275' y='244' fill='#cbd5e1' font-family='monospace' font-size='9'>HP {:.0}/20  Food {}/20</text>\
         <text x='125' y='255' fill='#64748b' font-family='monospace' font-size='9'>SYNTHETIC POV STREAM · INV SLOTS: {}</text>",
        hp_pct,
        bot.health,
        bot.food,
        bot.slots.len()
    );

    let _ = writeln!(svg, "</svg>");
    svg.into_bytes()
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
        .replace('"', "&quot;")
}
