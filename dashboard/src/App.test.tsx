import { describe, it, expect, vi, beforeEach } from 'vitest';
import React, { act } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';

const SAMPLE_BOT = {
  bot_id: 'kyro-1',
  bot_name: 'Kyro',
  body_kind: 'ServerFakePlayer',
  mc_version: '1.21.1',
  loader: 'fabric',
  dimension: 'minecraft:overworld',
  pos: { x: 12.5, y: 74, z: -8.5 },
  yaw: 0,
  pitch: 0,
  health: 20,
  food: 20,
  role: {
    preset_name: 'scout',
    weights: { Mining: 0.5, Courier: 0.9 },
    strict_specialist: false,
    interruptible_threshold: 5,
    preferred_loadout: [],
  },
  active_task: 'Fly to (80, 75, -80)',
  paused: false,
  slots: [
    { slot: 7, item_id: 'minecraft:elytra', count: 1, max_count: 1, category: 'gear', nested_items: [] },
    { slot: 8, item_id: 'minecraft:firework_rocket', count: 32, max_count: 64, category: 'gear', nested_items: [] },
  ],
  active_waypoints: [{ pos: { x: 80, y: 75, z: -80 } }],
  camera_source: 'opengl_3d',
};

const FORBIDDEN_MANUAL_LABELS = new Set([
  'w',
  'a',
  's',
  'd',
  'jump',
  'sneak',
  'sprint',
  'dig',
  'place',
  'release all',
  'esc',
]);

function assertNoManualControls(container: HTMLElement) {
  const buttons = Array.from(container.querySelectorAll('button'));
  for (const btn of buttons) {
    const label = (btn.textContent ?? '').trim().toLowerCase();
    expect(
      FORBIDDEN_MANUAL_LABELS.has(label),
      `Unexpected manual game control button found: "${label}"`,
    ).toBe(false);
  }
}

describe('Myriad Dashboard UI', () => {
  beforeEach(() => {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
      fillStyle: '',
      strokeStyle: '',
      lineWidth: 1,
      font: '',
      fillRect: vi.fn(),
      strokeRect: vi.fn(),
      fillText: vi.fn(),
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      arc: vi.fn(),
      fill: vi.fn(),
      stroke: vi.fn(),
      closePath: vi.fn(),
      setLineDash: vi.fn(),
    } as unknown as CanvasRenderingContext2D);

    vi.stubGlobal(
      'fetch',
      vi.fn().mockImplementation(async (url: string) => {
        const s = String(url);
        if (s.includes('/api/world/map')) {
          return {
            ok: true,
            json: async () => [
              { x: 12, y: 64, z: -8, block_id: 'minecraft:grass_block', traits: 1 },
            ],
          };
        }
        if (s.includes('/api/learning')) {
          return {
            ok: true,
            json: async () => ({
              total_trails: 42,
              active_penalties: 2,
              observations: [
                {
                  id: 1,
                  player_name: 'DevPlayer',
                  dimension: 'minecraft:overworld',
                  pos: { x: 10, y: 64, z: -4 },
                  kind: 'break_block',
                  detail: 'minecraft:oak_log',
                  observed_at_ms: 1000,
                },
              ],
              macros: [
                {
                  macro_key: 'break_block:oak_log->interact_block:crafting_table',
                  trigger_context: 'break_block:oak_log',
                  sequence_json: '[]',
                  support_count: 5,
                  updated_at_ms: 1000,
                },
              ],
              failures: [
                {
                  id: 1,
                  bot_name: 'Kyro',
                  dimension: 'minecraft:overworld',
                  pos: { x: 24, y: 64, z: 18 },
                  action_kind: 'navigation',
                  target_desc: '(30, 64, 18)',
                  reason: 'waypoint_stalled',
                  penalty: 28.0,
                  occurred_at_ms: 1000,
                },
              ],
              landmarks: [
                {
                  kind: 'chest',
                  label: 'Base Storage Chest',
                  dimension: 'minecraft:overworld',
                  pos: { x: 2, y: 64, z: 2 },
                  updated_at_ms: 1000,
                },
              ],
            }),
          };
        }
        if (s.includes('/api/modpack/plan')) {
          return {
            ok: true,
            json: async () => ({
              target_item: 'minecraft:wooden_pickaxe',
              target_qty: 1,
              steps: [
                {
                  recipe_id: 'minecraft:oak_planks',
                  machine_type: 'crafting_table',
                  output_item: 'minecraft:oak_planks',
                  runs: 1,
                  produced_qty: 4,
                  inputs_consumed: [['minecraft:oak_log', 1]],
                  catalysts_required: [],
                  byproducts: [],
                  energy_cost: 0,
                  duration_ticks: 10,
                },
              ],
              raw_materials_needed: { 'minecraft:oak_log': 2 },
              catalysts_needed: [],
              leftover_byproducts: {},
              total_energy: 0,
              total_ticks: 30,
              missing_machines: [],
            }),
          };
        }
        if (s.includes('/api/modpack')) {
          return {
            ok: true,
            json: async () => ({
              recipe_count: 1420,
              catalog_count: 1380,
              quests_count: 0,
              mods: [{ mod_id: 'minecraft', count: 1420 }],
              machines: [{ machine: 'crafting_table', count: 1100 }],
              sample_recipes: [
                {
                  recipe_id: 'minecraft:wooden_pickaxe',
                  machine_type: 'crafting_table',
                  inputs: [['minecraft:oak_planks', 3], ['minecraft:stick', 2]],
                  catalysts: [],
                  outputs: [['minecraft:wooden_pickaxe', 1]],
                  byproducts: [],
                  energy_per_tick: 0,
                  duration_ticks: 10,
                },
              ],
            }),
          };
        }
        if (s.includes('/api/ai/config')) {
          return {
            ok: true,
            json: async () => ({
              backend: 'local_procedural',
              base_url: 'http://127.0.0.1:11434',
              model: 'qwen2.5:3b',
              api_key_configured: false,
              autonomy_enabled: true,
              chatter_mode: 'natural',
              sidecar_connected: false,
            }),
          };
        }
        if (s.includes('/api/strategies')) {
          return {
            ok: true,
            json: async () => [
              {
                strategy: {
                  id: 'smelt_raw',
                  name: 'Vanilla Blast Smelt',
                  kind: 'furnace',
                  setup_minutes: 1,
                  yield_per_minute: 12,
                  power_fe_tick: 0,
                  risk_score: 0.1,
                },
                eligible: true,
                ineligible_reason: null,
                overall_score: 0.91,
                estimated_total_minutes: 1.5,
                summary: 'Ready',
              },
            ],
          };
        }
        if (s.includes('/api/bots/')) {
          return {
            ok: true,
            json: async () => ({
              gui: {},
              settings: {},
              session: { in_world: true },
              worlds: {},
              lan_worlds: {},
              last_result: {},
              updated_at_ms: 1000,
            }),
          };
        }
        return {
          ok: true,
          json: async () => ({
            bots: [SAMPLE_BOT],
            players: [],
            world_env: { world_time: 1000, is_day: true, raining: false },
            contracts: [{ id: 'c-1', title: 'Fly to Ridge', status: 'Assigned', assigned_bot: 'Kyro' }],
            chat: [{ id: 1, sender: 'Kyro', text: 'Gliding out now!', kind: 'bot', timestamp_ms: 1000 }],
            zones: [],
            storage: [],
            stock_rules: [],
            recipe_count: 1420,
            loaded_sections: 18,
            autonomy_profile: 'personal_proactive',
            lan_worlds: [],
            htn_plans: [],
            pending_approvals: [],
          }),
        };
      }),
    );
  });

  it('switches across all 8 dedicated views without any manual game control buttons', async () => {
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    await act(async () => {
      root.render(<App />);
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20));
    });

    expect(container.textContent).toContain('Live World & Trajectory Radar');
    assertNoManualControls(container);

    const navLabels = [
      'Agents',
      'Command & Chat',
      'Vision',
      'Learning',
      'Modpack',
      'Storage & Zones',
      'Settings',
    ];

    for (const label of navLabels) {
      const btn = Array.from(container.querySelectorAll('nav button')).find((b) =>
        (b.textContent ?? '').includes(label),
      ) as HTMLButtonElement | undefined;
      expect(btn, `Sidebar button "${label}" should exist`).toBeTruthy();

      await act(async () => {
        btn?.click();
      });
      await act(async () => {
        await new Promise((r) => setTimeout(r, 20));
      });

      assertNoManualControls(container);

      if (label === 'Agents') {
        expect(container.textContent).toContain('Elytra + Rockets Ready');
      } else if (label === 'Learning') {
        expect(container.textContent).toContain('break_block:oak_log->interact_block:crafting_table');
        expect(container.textContent).toContain('waypoint_stalled');
      } else if (label === 'Modpack') {
        expect(container.textContent).toContain('Dependency Tree & Recipe Planner');
        expect(container.textContent).toContain('minecraft:oak_planks');
      } else if (label === 'Vision') {
        expect(container.textContent).toContain('First Person');
        expect(container.textContent).toContain('Third Person');
      }
    }

    await act(async () => {
      root.unmount();
    });
    container.remove();
  });
});
