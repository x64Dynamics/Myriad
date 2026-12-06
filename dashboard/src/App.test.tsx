import { describe, it, expect, vi, beforeEach } from 'vitest';
import React, { act } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { BidChatConsole } from './components/BidChatConsole';
import { BotSettingsDeck } from './components/BotSettingsDeck';
import { LiveStreamStudio } from './components/LiveStreamStudio';
import { StorageExplorer } from './components/StorageExplorer';
import { WorldServerLanHub } from './components/WorldServerLanHub';

const SAMPLE_BOT = {
  bot_id: 'kingo-1',
  bot_name: 'Kingo',
  body_kind: 'HeadlessModdedClient',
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
};

describe('Myriad Dashboard UI', () => {
  beforeEach(() => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({
        ok: true,
        json: async () => ({
          bots: [SAMPLE_BOT],
          contracts: [],
          chat: [{ id: 1, sender: 'Kingo', text: "I'm free! On my way.", kind: 'negotiation', timestamp_ms: 1 }],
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
          recipe_count: 1500,
          loaded_sections: 16,
          autonomy_profile: 'personal_proactive',
          lan_worlds: [{ motd: 'Local LAN World', address: '127.0.0.1:41234', port: 41234, discovered_at_ms: 1 }],
          gui: { screen_open: true, screen_class: 'TitleScreen', widgets: [], slots: [] },
          settings: { fov: 70, renderDistance: 8 },
          session: { in_world: false, lan_port: 0 },
          worlds: { worlds: [] },
          lan_worlds_map: { servers: [] },
        }),
      }),
    );
  });

  it('renders App shell, navigation tabs, and squad header', async () => {
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);
    await act(async () => {
      root.render(<App />);
    });
    expect(container.textContent).toContain('MYRIAD');
    expect(container.textContent).toContain('Overview & Squad');
    expect(container.textContent).toContain('Live Streams & KVM');
    expect(container.textContent).toContain('Worlds, Servers & LAN');
    expect(container.textContent).toContain('Settings & Headless');
    expect(container.textContent).toContain('Base Storage');
    root.unmount();
    container.remove();
  });

  it('renders BidChatConsole preset commands and StorageExplorer rows', async () => {
    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);
    await act(async () => {
      root.render(
        <div>
          <BidChatConsole
            chat={[{ id: 1, sender: 'Kyro', text: 'Busy mining diamonds', kind: 'negotiation', timestamp_ms: 1 }]}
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
    expect(container.textContent).toContain('Busy mining diamonds');
    expect(container.textContent).toContain('Safety Approval #apr-99');
    expect(container.textContent).toContain('Approve');
    expect(container.textContent).toContain('HTN [Kingo]: Collect dropped loot from Player');
    expect(container.textContent).toContain('minecraft:iron_ingot');
    expect(container.textContent).toContain('Fetch 32');
    root.unmount();
    container.remove();
  });

  it('renders LiveStreamStudio, WorldServerLanHub, and BotSettingsDeck controls', async () => {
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
        </div>,
      );
    });
    expect(container.textContent).toContain('Multi-Cam Live Wall');
    expect(container.textContent).toContain('Live KVM Viewport: Kingo');
    expect(container.textContent).toContain('Open World to LAN');
    expect(container.textContent).toContain('Spawn In-World FakePlayer');
    expect(container.textContent).toContain('Minecraft Client & Bot Settings');
    expect(container.textContent).toContain('Headless No-Render Mixin');
    root.unmount();
    container.remove();
  });
});
