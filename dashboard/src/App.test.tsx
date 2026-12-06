import { describe, it, expect, vi, beforeEach } from 'vitest';
import React, { act } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { BidChatConsole } from './components/BidChatConsole';
import { StorageExplorer } from './components/StorageExplorer';

describe('Myriad Dashboard UI', () => {
  beforeEach(() => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({
        ok: true,
        json: async () => ({
          bots: [
            {
              bot_id: 'kingo-1',
              bot_name: 'Kingo',
              body_kind: 'Protocol',
              mc_version: '1.21.1',
              loader: 'protocol',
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
            },
          ],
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
          <BidChatConsole chat={[{ id: 1, sender: 'Kyro', text: 'Busy mining diamonds', kind: 'negotiation', timestamp_ms: 1 }]} onCommandSent={() => {}} />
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
    expect(container.textContent).toContain('minecraft:iron_ingot');
    expect(container.textContent).toContain('Fetch 32');
    root.unmount();
    container.remove();
  });
});
