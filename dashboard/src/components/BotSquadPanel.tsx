import React, { useEffect, useState } from 'react';
import {
  botFrameUrl,
  ConnectedBot,
  disconnectBot,
  sendCommand,
  toggleBotPause,
  updateBotRole,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  selectedBot?: string | null;
  onSelectBot?: (name: string) => void;
  onRefresh: () => void;
  onOpenKvm?: (botName: string) => void;
}

export const BotSquadPanel: React.FC<Props> = ({
  bots,
  selectedBot,
  onSelectBot,
  onRefresh,
  onOpenKvm,
}) => {
  const [expandedBot, setExpandedBot] = useState<string | null>(null);
  const [thumbTick, setThumbTick] = useState(1);

  useEffect(() => {
    const id = window.setInterval(() => setThumbTick((t) => t + 1), 2500);
    return () => window.clearInterval(id);
  }, []);

  const visibleBots = bots.filter((b) => b.body_kind !== 'ServerPlugin');

  const handleWeightChange = async (bot: ConnectedBot, domain: string, val: number) => {
    const updated = {
      ...bot.role,
      weights: { ...bot.role.weights, [domain]: val },
    };
    await updateBotRole(bot.bot_name, updated);
    onRefresh();
  };

  const quickOrder = async (cmd: string) => {
    await sendCommand(cmd);
    onRefresh();
  };

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2>Community Roster ({visibleBots.length})</h2>
          <div className="subtext">Active AI companions, personas, live POVs &amp; tactical shortcuts</div>
        </div>
      </div>

      {visibleBots.length === 0 ? (
        <p className="subtext" style={{ margin: 0 }}>
          No agents connected yet. Launch <code>runClient</code> or open the Worlds &amp; Servers tab to spawn FakePlayers or Protocol bots.
        </p>
      ) : (
        <div className="squad-list">
          {visibleBots.map((bot) => {
            const isHuman = bot.body_kind === 'HumanClient';
            const hpPct = Math.min(100, Math.max(0, (bot.health / 20) * 100));
            const foodPct = Math.min(100, Math.max(0, (bot.food / 20) * 100));
            const initials = bot.bot_name.slice(0, 2).toUpperCase();
            return (
              <div
                className="squad-item"
                key={bot.bot_id}
                style={{
                  borderColor: selectedBot === bot.bot_name ? 'var(--accent-sky)' : undefined,
                }}
              >
                <div className="row" style={{ justifyContent: 'space-between', alignItems: 'flex-start' }}>
                  <div className="row" style={{ flex: 1, minWidth: 200 }}>
                    <img
                      src={botFrameUrl(bot.bot_name, thumbTick)}
                      alt={`${bot.bot_name} live camera`}
                      className="mini-pov"
                      onClick={() => onOpenKvm?.(bot.bot_name)}
                    />
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 4, minWidth: 0, flex: 1 }}>
                      <div className="row">
                        <span className={`bot-avatar ${isHuman ? 'human' : ''}`}>{initials}</span>
                        <strong style={{ fontSize: '0.94rem' }}>{bot.bot_name}</strong>
                        <span className={`tag ${isHuman ? 'amber' : 'emerald'}`}>
                          {isHuman ? 'Human Client' : bot.role.preset_name}
                        </span>
                        <span className={`tag ${bot.camera_source === 'opengl_3d' ? 'sky' : ''}`}>
                          {bot.camera_source === 'opengl_3d' ? '3D Live' : 'Voxel POV'}
                        </span>
                        {bot.paused && <span className="tag amber">Paused</span>}
                      </div>
                      <div className="subtext" style={{ color: 'var(--text-primary)' }}>
                        {bot.active_task ? (
                          <span className="tag sky">{bot.active_task}</span>
                        ) : (
                          <span>{bot.activity ?? (isHuman ? 'In Game' : 'Ready in community')}</span>
                        )}
                      </div>
                      <div className="subtext mono">
                        XYZ ({bot.pos.x.toFixed(1)}, {bot.pos.y.toFixed(1)}, {bot.pos.z.toFixed(1)})
                        {bot.persona ? ` · ${bot.persona.archetype}` : ''}
                      </div>
                    </div>
                  </div>

                  <div className="row">
                    {onOpenKvm && (
                      <button className="primary" onClick={() => onOpenKvm(bot.bot_name)}>
                        Focus Cam
                      </button>
                    )}
                    <button
                      className="secondary"
                      onClick={() => {
                        onSelectBot?.(bot.bot_name);
                        setExpandedBot(expandedBot === bot.bot_id ? null : bot.bot_id);
                      }}
                    >
                      {expandedBot === bot.bot_id ? 'Hide' : 'Roles & Inv'}
                    </button>
                  </div>
                </div>

                {/* Health + Food bars */}
                <div className="row" style={{ gap: 12, fontSize: '0.76rem', color: 'var(--text-secondary)' }}>
                  <span className="mono">HP {bot.health.toFixed(0)}</span>
                  <div className="bar-track">
                    <div className="bar-fill-hp" style={{ width: `${hpPct}%` }} />
                  </div>
                  <span className="mono">Food {bot.food}</span>
                  <div className="bar-track">
                    <div className="bar-fill-food" style={{ width: `${foodPct}%` }} />
                  </div>
                </div>

                {/* Quick tactical actions for autonomous bots */}
                {!isHuman && (
                  <div className="row" style={{ gap: 6 }}>
                    <button className="chip" onClick={() => void quickOrder(`${bot.bot_name} come to me`)}>
                      Come Here
                    </button>
                    <button className="chip" onClick={() => void quickOrder(`${bot.bot_name} follow me`)}>
                      Follow
                    </button>
                    <button className="chip" onClick={() => void quickOrder(`${bot.bot_name} guard me`)}>
                      Guard
                    </button>
                    <button className="chip" onClick={() => void quickOrder(`${bot.bot_name} chop 4 oak logs`)}>
                      Chop Wood
                    </button>
                    <button className="chip" onClick={() => void quickOrder(`${bot.bot_name} explore`)}>
                      Explore
                    </button>
                    <button className="chip" onClick={() => void quickOrder(`${bot.bot_name} stop`)}>
                      Stop
                    </button>
                    <button
                      className="chip"
                      onClick={async () => {
                        await toggleBotPause(bot.bot_name, !bot.paused);
                        onRefresh();
                      }}
                    >
                      {bot.paused ? 'Resume' : 'Pause'}
                    </button>
                    <button
                      className="chip"
                      onClick={async () => {
                        await disconnectBot(bot.bot_name);
                        onRefresh();
                      }}
                    >
                      Despawn
                    </button>
                  </div>
                )}

                {expandedBot === bot.bot_id && (
                  <div style={{ borderTop: '1px solid var(--border-subtle)', paddingTop: 10 }}>
                    {bot.persona && (
                      <div className="subtext" style={{ marginBottom: 8 }}>
                        Persona: <strong style={{ color: 'var(--text-primary)' }}>{bot.persona.archetype}</strong> · Traits:{' '}
                        {bot.persona.traits.join(', ')}
                      </div>
                    )}
                    <div className="subtext" style={{ marginBottom: 6 }}>
                      Role Domain Weights:
                    </div>
                    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(145px, 1fr))', gap: 8 }}>
                      {Object.entries(bot.role.weights).map(([dom, val]) => (
                        <label key={dom} className="setting-row">
                          <span>
                            {dom}: {Math.round(val * 100)}%
                          </span>
                          <input
                            type="range"
                            min={0}
                            max={1}
                            step={0.05}
                            value={val}
                            onChange={(e) => handleWeightChange(bot, dom, parseFloat(e.target.value))}
                          />
                        </label>
                      ))}
                    </div>
                    <div className="subtext" style={{ marginTop: 10, marginBottom: 5 }}>
                      Inventory ({bot.slots.length} stacks):
                    </div>
                    <div className="row" style={{ gap: 5 }}>
                      {bot.slots.length === 0 ? (
                        <span className="tag">Empty / awaiting sync</span>
                      ) : (
                        bot.slots.map((s) => (
                          <span className="tag mono" key={`${s.slot}-${s.item_id}`}>
                            {s.item_id.replace('minecraft:', '')} x{s.count}
                            {s.nested_items.length > 0 ? ` (+${s.nested_items.length})` : ''}
                          </span>
                        ))
                      )}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
