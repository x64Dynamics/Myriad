import React, { useState } from 'react';
import {
  botFrameUrl,
  ConnectedBot,
  disconnectBot,
  toggleBotPause,
  updateBotRole,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  onRefresh: () => void;
  onOpenKvm?: (botName: string) => void;
}

export const BotSquadPanel: React.FC<Props> = ({ bots, onRefresh, onOpenKvm }) => {
  const [expandedBot, setExpandedBot] = useState<string | null>(null);

  const handleWeightChange = async (bot: ConnectedBot, domain: string, val: number) => {
    const updated = {
      ...bot.role,
      weights: { ...bot.role.weights, [domain]: val },
    };
    await updateBotRole(bot.bot_name, updated);
    onRefresh();
  };

  return (
    <div className="card">
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <h2>Connected Bot Squad ({bots.length})</h2>
        <span className="pill accent">Role-Fluid + Strict Specialists</span>
      </div>

      {bots.length === 0 ? (
        <p style={{ color: 'var(--muted)', margin: 0, fontSize: '0.88rem' }}>
          No bots connected yet. Launch <code>myriad bot spawn</code>, open the Worlds/LAN Hub, or attach the Fabric mod to connect to <code>:9400</code>.
        </p>
      ) : (
        bots.map((bot) => (
          <div className="bot-card" key={bot.bot_id}>
            <div className="row" style={{ justifyContent: 'space-between', alignItems: 'flex-start' }}>
              <div className="row" style={{ flex: 1 }}>
                <img
                  src={botFrameUrl(bot.bot_name)}
                  alt={`${bot.bot_name} mini POV`}
                  className="mini-pov"
                />
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div className="row">
                    <strong>{bot.bot_name}</strong>
                    <span className="pill">{bot.role.preset_name}</span>
                    <span className="pill">{bot.body_kind} ({bot.mc_version})</span>
                  </div>
                  <div style={{ fontSize: '0.8rem', color: 'var(--muted)' }}>
                    Task: <strong style={{ color: 'var(--text)' }}>{bot.active_task ?? 'Idle (ready for contracts)'}</strong>
                  </div>
                </div>
              </div>

              <div className="row">
                {onOpenKvm && (
                  <button className="primary" onClick={() => onOpenKvm(bot.bot_name)}>
                    Live KVM
                  </button>
                )}
                <button
                  className="secondary"
                  onClick={() => setExpandedBot(expandedBot === bot.bot_id ? null : bot.bot_id)}
                >
                  {expandedBot === bot.bot_id ? 'Hide Details' : 'Roles & Inv'}
                </button>
                <button
                  className="secondary"
                  onClick={async () => {
                    await toggleBotPause(bot.bot_name, !bot.paused);
                    onRefresh();
                  }}
                >
                  {bot.paused ? 'Resume' : 'Pause'}
                </button>
                <button
                  className="secondary"
                  onClick={async () => {
                    await disconnectBot(bot.bot_name);
                    onRefresh();
                  }}
                >
                  Disconnect
                </button>
              </div>
            </div>

            <div className="row" style={{ fontSize: '0.8rem', color: 'var(--muted)', justifyContent: 'space-between' }}>
              <span>Dimension: {bot.dimension}</span>
              <span>
                XYZ: {bot.pos.x.toFixed(1)}, {bot.pos.y.toFixed(1)}, {bot.pos.z.toFixed(1)} | HP {bot.health.toFixed(0)}/20
              </span>
            </div>

            <div className="stat-bar">
              <div className="stat-fill" style={{ width: `${Math.min(100, (bot.health / 20) * 100)}%` }} />
            </div>

            {expandedBot === bot.bot_id && (
              <div style={{ marginTop: 6, borderTop: '1px solid var(--border)', paddingTop: 8 }}>
                <div style={{ fontSize: '0.8rem', color: 'var(--muted)', marginBottom: 6 }}>
                  Role Weight Tuning:
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(140px, 1fr))', gap: 6 }}>
                  {Object.entries(bot.role.weights).map(([dom, val]) => (
                    <label key={dom} style={{ fontSize: '0.78rem', display: 'flex', flexDirection: 'column', gap: 2 }}>
                      <span>{dom}: {Math.round(val * 100)}%</span>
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
                <div style={{ fontSize: '0.8rem', color: 'var(--muted)', marginTop: 8 }}>
                  Inventory &amp; Nested Shulkers ({bot.slots.length} stacks):
                </div>
                <div className="row" style={{ marginTop: 4 }}>
                  {bot.slots.length === 0 ? (
                    <span className="pill">Empty / awaiting snapshot</span>
                  ) : (
                    bot.slots.map((s) => (
                      <span className="pill" key={`${s.slot}-${s.item_id}`}>
                        {s.item_id} x{s.count}
                        {s.nested_items.length > 0 ? ` (+${s.nested_items.length} nested)` : ''}
                      </span>
                    ))
                  )}
                </div>
              </div>
            )}
          </div>
        ))
      )}
    </div>
  );
};
