import { describe, it, expect, vi, beforeEach } from 'vitest';
import React, { act } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { BidChatConsole } from './components/BidChatConsole';
import { BotSettingsDeck } from './components/BotSettingsDeck';
import { BotSquadPanel } from './components/BotSquadPanel';
import { LiveMap2D } from './components/LiveMap2D';
import { LiveStreamStudio } from './components/LiveStreamStudio';
import { StorageExplorer } from './components/StorageExplorer';
import { StrategyFactoryView } from './components/StrategyFactoryView';
import { WorldServerLanHub } from './components/WorldServerLanHub';
import { ZoneAndSyncPanel } from './components/ZoneAndSyncPanel';

const SAMPLE_BOT = {
  bot_id: 'kingo-1',
  bot_name: 'Kingo',
  body_kind: 'FakePlayer',
  mc_version: '1.21.1',
  loader: 'fabric',
  dimension: 'minecraft:overworld',
  pos: { x: 4.5, y: 64, z: 4.5 },
  yaw: 0,
  pitch: 0,
  health: 20,
  food: 20,
  role: {
    preset_name: 'all_in_one',
    weights: { Mining: 0.82, Courier: 0.88 },
    strict_specialist: false,
    interruptible_threshold: 5,
    preferred_loadout: [],
  },
  active_task: null,
  paused: false,
  slots: [],
  active_waypoints: [],
  camera_source: 'opengl_3d',
};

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
        if (String(url).includes('/api/world/map')) {
          return {
            ok: true,
            json: async () => ({
              center_x: 4,
              center_z: 4,
              radius: 28,
              dimension: 'minecraft:overworld',
              cells: [{ x: 4, z: 4, y: 64, block_id: 'minecraft:grass_block', hazard: false }],
            }),
          };
        }
        if (String(url).includes('/api/ai/config')) {
          return {
            ok: true,
            json: async () => ({
              backend: 'local_procedural',
              base_url: 'http://127.0.0.1:11434',
              model: 'qwen2.5:3b',
              autonomy_enabled: true,
              ambient_chatter_secs: 60,
              proactive_help: true,
              configured_key: false,
              sidecar_url: 'http://127.0.0.1:8090',
            }),
          };
        }
        if (String(url).includes('/api/strategies')) {
          return {
            ok: true,
            json: async () => [
              {
                strategy: { id: 'smelt_raw', name: 'Smelt Raw Ore' },
                eligible: true,
                ineligible_reason: '',
                estimated_total_minutes: 1.5,
                overall_score: 0.92,
              },
            ],
          };
        }
        return {
          ok: true,
          json: async () => ({
            bots: [SAMPLE_BOT],
            players: [
              {
                uuid: 'dev-uuid',
                name: 'DevPlayer',
                dimension: 'minecraft:overworld',
                pos: { x: 12, y: 64, z: 8 },
                yaw: 45,
                pitch: 0,
                health: 20,
                food: 20,
                game_mode: 'survival',
                updated_at_ms: 1,
              },
            ],
            contracts: [],
            chat: [{ id: 1, sender: 'Kingo', text: "Heading over now!", kind: 'negotiation', timestamp_ms: 1 }],
            zones: [],
            storage: [
              {
                container_id: 'c1',
                container_kind: 'chest',
                dimension: 'minecraft:overworld',
                pos: { x: 2, y: 64, z: 2 },
                label: '[Ores & Metals]',
                item_id: 'minecraft:iron_ingot',
                count: 256,
                category: 'ores_metals',
                mod_id: 'minecraft',
              },
            ],
            stock_rules: [],
            pending_approvals: [],
            htn_plans: [],
            recipe_count: 1500,
            loaded_sections: 16,
            autonomy_profile: 'personal_proactive',
            lan_worlds: [{ motd: 'Local LAN World', address: '127.0.0.1:41234', port: 41234, discovered_at_ms: 1 }],
            ai_config: {
              backend: 'local_procedural',
              base_url: 'http://127.0.0.1:11434',
              model: 'qwen2.5:3b',
              autonomy_enabled: true,
              ambient_chatter_secs: 60,
              proactive_help: true,
              configured_key: false,
              sidecar_url: 'http://127.0.0.1:8090',
            },
            gui: { screen_open: true, screen_class: 'TitleScreen', widgets: [], slots: [] },
            settings: { fov: 70, renderDistance: 8 },
            session: { in_world: false, lan_port: 0 },
            worlds: { worlds: [] },
            lan_worlds_map: { servers: [] },
          }),
        };
      }),
    );
  });

  it('renders App shell, navigation tabs, and squad roster', async () => {
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);
    await act(async () => {
      root.render(<App />);
    });
    expect(container.textContent).toContain('MYRIAD');
    expect(container.textContent).toContain('Command Center');
    expect(container.textContent).toContain('Cameras & KVM');
    expect(container.textContent).toContain('Worlds & Servers');
    expect(container.textContent).toContain('AI & Settings');
    expect(container.textContent).toContain('Base Storage');
    expect(container.textContent).toContain('Strategies & Stock');
    expect(container.textContent).toContain('Zones & Sync');
    root.unmount();
    container.remove();
  });

  it('renders LiveMap2D, BotSquadPanel, BidChatConsole, and StorageExplorer', async () => {
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);
    await act(async () => {
      root.render(
        <div>
          <LiveMap2D
            bots={[SAMPLE_BOT]}
            players={[]}
            zones={[]}
            storage={[]}
            selectedBot="Kingo"
          />
          <BotSquadPanel bots={[SAMPLE_BOT]} selectedBot="Kingo" onRefresh={() => {}} />
          <BidChatConsole
            chat={[{ id: 1, sender: 'Kyro', text: 'Chopping oak logs near the ridge', kind: 'negotiation', timestamp_ms: 1 }]}
            pendingApprovals={[
              {
                approval_id: 'apr-99',
                requester: 'Player',
                action_summary: 'Craft 1x minecraft:nether_star',
                item_id: 'minecraft:nether_star',
                qty: 1,
                status: 'pending',
                created_at_ms: 1,
              },
            ]}
            htnPlans={[
              {
                plan_id: 'htn-c1',
                contract_id: 'c-1',
                title: 'Collect dropped loot from Player',
                bot_name: 'Kingo',
                dimension: 'minecraft:overworld',
                current_step: 1,
                status: 'running',
                detour_injected: false,
                updated_at_ms: 1,
                steps: [
                  { label: 'Navigate to Player', status: 'Completed' },
                  { label: 'Check Overflow & Collect Drops', status: 'Running' },
                ],
              },
            ]}
            onCommandSent={() => {}}
          />
          <StorageExplorer
            storage={[
              {
                container_id: 'c1',
                container_kind: 'chest',
                dimension: 'minecraft:overworld',
                pos: { x: 2, y: 64, z: 2 },
                label: '[Ores]',
                item_id: 'minecraft:iron_ingot',
                count: 128,
                category: 'ores_metals',
                mod_id: 'minecraft',
              },
            ]}
            onAction={() => {}}
          />
        </div>,
      );
    });
    expect(container.textContent).toContain('Tactical 2D World Map');
    expect(container.textContent).toContain('Community Roster');
    expect(container.textContent).toContain('Kingo');
    expect(container.textContent).toContain('Chopping oak logs near the ridge');
    expect(container.textContent).toContain('Safety Approval #apr-99');
    expect(container.textContent).toContain('Approve');
    expect(container.textContent).toContain('HTN [Kingo]: Collect dropped loot from Player');
    expect(container.textContent).toContain('minecraft:iron_ingot');
    expect(container.textContent).toContain('Fetch 32');
    root.unmount();
    container.remove();
  });

  it('renders LiveStreamStudio, WorldServerLanHub, BotSettingsDeck, StrategyFactoryView, and ZoneAndSyncPanel', async () => {
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);
    await act(async () => {
      root.render(
        <div>
          <LiveStreamStudio bots={[SAMPLE_BOT]} selectedBot="Kingo" onSelectBot={() => {}} onRefresh={() => {}} />
          <WorldServerLanHub
            bots={[SAMPLE_BOT]}
            lanWorlds={[{ motd: 'Local LAN World', address: '127.0.0.1:41234', port: 41234, discovered_at_ms: 1 }]}
            selectedBot="Kingo"
            onSelectBot={() => {}}
            onRefresh={() => {}}
          />
          <BotSettingsDeck bots={[SAMPLE_BOT]} selectedBot="Kingo" onSelectBot={() => {}} />
          <StrategyFactoryView stockRules={[]} recipeCount={1500} onRefresh={() => {}} />
          <ZoneAndSyncPanel zones={[]} onRefresh={() => {}} />
        </div>,
      );
    });
    expect(container.textContent).toContain('Multi-Cam Live Wall');
    expect(container.textContent).toContain('Live KVM Viewport: Kingo');
    expect(container.textContent).toContain('Open World to LAN');
    expect(container.textContent).toContain('Spawn In-World FakePlayer');
    expect(container.textContent).toContain('AI Model & Community Behavior');
    expect(container.textContent).toContain('Minecraft Client & Bot Settings');
    expect(container.textContent).toContain('Headless No-Render Mixin');
    expect(container.textContent).toContain('Multi-Strategy Evaluator');
    expect(container.textContent).toContain('Zones & Safety Boundaries');
    root.unmount();
    container.remove();
  });
});
