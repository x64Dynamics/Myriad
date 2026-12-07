import React, { useState } from 'react';
import {
  ConnectedBot,
  disconnectBot,
  formatBodyKind,
  HtnPlanDto,
  joinAutonomousPlayer,
  toggleBotPause,
  updateBotRole,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  htnPlans: HtnPlanDto[];
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
  onRefresh: () => void;
}

const ROLE_PRESETS = ['all_in_one', 'scout', 'miner', 'farmer', 'builder', 'redstone', 'factory', 'combat'];
const MC_VERSIONS = ['1.21.1', '1.7.10'];

export const AgentsView: React.FC<Props> = ({
  bots,
  htnPlans,
  selectedBot,
  onSelectBot,
  onRefresh,
}) => {
  const workers = bots.filter((b) => b.body_kind !== 'HumanClient' && b.body_kind !== 'ServerPlugin');
  const active =
    workers.find((b) => b.bot_name === selectedBot) ??
    workers[0] ??
    bots.find((b) => b.bot_name === selectedBot) ??
    bots[0] ??
    null;

  const [playerName, setPlayerName] = useState('Kyro');
  const [role, setRole] = useState('miner');
  const [mcVersion, setMcVersion] = useState('1.21.1');
  const [serverAddr, setServerAddr] = useState('127.0.0.1:25565');
  const [notice, setNotice] = useState('');

  const activePlan = active
    ? htnPlans.find((p) => p.bot_name === active.bot_name && p.status === 'running') ??
      htnPlans.find((p) => p.bot_name === active.bot_name)
    : undefined;

  const hasElytra =
    active?.slots.some((s) => s.count > 0 && s.item_id.includes('elytra')) ?? false;
  const hasRockets =
    active?.slots.some((s) => s.count > 0 && s.item_id.includes('firework_rocket')) ?? false;

  const connectAgent = async (nameOverride?: string, roleOverride?: string) => {
    const finalName = (nameOverride ?? playerName).trim() || 'Kyro';
    const finalRole = roleOverride ?? role;
    await joinAutonomousPlayer({
      bot_name: finalName,
      role: finalRole,
      mc_addr: serverAddr.trim() || '127.0.0.1:25565',
      mc_version: mcVersion,
    });
    setNotice(`Connecting Autonomous Player ${finalName} [${finalRole}] (${mcVersion})`);
    onRefresh();
  };

  return (
    <div className="stack-col">
      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Deploy Autonomous Clients</h2>
            <p className="subtext">
              Join full TCP Minecraft client companions onto 1.21.1 or 1.7.10 servers.
            </p>
          </div>
          {notice && <span className="tag emerald">{notice}</span>}
        </div>
        <div className="row" style={{ flexWrap: 'wrap', gap: 10 }}>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void connectAgent();
            }}
            className="row"
            style={{ flex: 1, flexWrap: 'wrap' }}
          >
            <input
              value={playerName}
              onChange={(e) => setPlayerName(e.target.value)}
              placeholder="Autonomous Player Name"
              aria-label="Autonomous Player Name"
              style={{ width: 150 }}
            />
            <select value={role} onChange={(e) => setRole(e.target.value)} aria-label="Agent Role">
              {ROLE_PRESETS.map((r) => (
                <option key={r} value={r}>
                  {r}
                </option>
              ))}
            </select>
            <select value={mcVersion} onChange={(e) => setMcVersion(e.target.value)} aria-label="Minecraft Version">
              {MC_VERSIONS.map((v) => (
                <option key={v} value={v}>
                  MC {v}
                </option>
              ))}
            </select>
            <input
              value={serverAddr}
              onChange={(e) => setServerAddr(e.target.value)}
              placeholder="127.0.0.1:25565"
              aria-label="Server Address"
              style={{ width: 155 }}
            />
            <button type="submit" className="primary">
              Connect Autonomous Player
            </button>
          </form>

          <div className="row">
            <button type="button" onClick={() => void connectAgent('Kyro', 'miner')}>
              Quick Join: Kyro
            </button>
            <button type="button" onClick={() => void connectAgent('Kingo', 'scout')}>
              Quick Join: Kingo
            </button>
          </div>
        </div>
      </div>

      <div className="master-detail">
        <div className="panel">
          <div className="panel-head">
            <h2>Connected Squad ({bots.length})</h2>
          </div>
          <div className="stack-col">
            {bots.length === 0 && <p className="subtext">No clients connected yet.</p>}
            {bots.map((b) => (
              <button
                key={b.bot_id}
                type="button"
                className={`list-btn ${active?.bot_name === b.bot_name ? 'active' : ''}`}
                onClick={() => onSelectBot(b.bot_name)}
              >
                <div className="row" style={{ justifyContent: 'space-between', width: '100%' }}>
                  <strong>{b.bot_name}</strong>
                  <span className={`tag ${b.paused ? 'amber' : 'emerald'}`}>
                    {b.paused ? 'Paused' : formatBodyKind(b.body_kind)}
                  </span>
                </div>
                <span className="subtext num">
                  {b.role.preset_name} · ({Math.round(b.pos.x)}, {Math.round(b.pos.y)}, {Math.round(b.pos.z)})
                </span>
              </button>
            ))}
          </div>
        </div>

        <div className="panel">
          {!active ? (
            <p className="subtext">Select an agent to inspect live vitals, autonomy role, HTN stages, and inventory.</p>
          ) : (
            <div className="stack-col">
              <div className="panel-head">
                <div>
                  <h2>{active.bot_name}</h2>
                  <p className="subtext">
                    {formatBodyKind(active.body_kind)} · {active.mc_version} ({active.loader}) · {active.dimension}
                  </p>
                </div>
                <div className="row">
                  {hasElytra && hasRockets && <span className="tag emerald">Elytra + Rockets Ready</span>}
                  {active.body_kind !== 'HumanClient' && active.body_kind !== 'ServerPlugin' && (
                    <>
                      <select
                        aria-label="Update role preset"
                        value={active.role.preset_name}
                        onChange={async (e) => {
                          await updateBotRole(active.bot_name, {
                            ...active.role,
                            preset_name: e.target.value,
                          });
                          onRefresh();
                        }}
                      >
                        {ROLE_PRESETS.map((r) => (
                          <option key={r} value={r}>
                            {r}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        onClick={async () => {
                          await toggleBotPause(active.bot_name, !active.paused);
                          onRefresh();
                        }}
                      >
                        {active.paused ? 'Resume Autonomy' : 'Pause Autonomy'}
                      </button>
                      <button
                        type="button"
                        className="danger"
                        onClick={async () => {
                          await disconnectBot(active.bot_name);
                          onRefresh();
                        }}
                      >
                        Disconnect
                      </button>
                    </>
                  )}
                </div>
              </div>

              <div className="kpi-grid">
                <div className="kpi-card">
                  <div className="kpi-label">Health</div>
                  <div className="kpi-value">{active.health.toFixed(1)} / 20</div>
                </div>
                <div className="kpi-card">
                  <div className="kpi-label">Food</div>
                  <div className="kpi-value">{active.food} / 20</div>
                </div>
                <div className="kpi-card">
                  <div className="kpi-label">Coordinates</div>
                  <div className="kpi-value mono" style={{ fontSize: '1.05rem' }}>
                    {Math.round(active.pos.x)}, {Math.round(active.pos.y)}, {Math.round(active.pos.z)}
                  </div>
                </div>
                <div className="kpi-card">
                  <div className="kpi-label">Waypoints</div>
                  <div className="kpi-value">{active.active_waypoints.length}</div>
                </div>
              </div>

              {activePlan && (
                <div>
                  <h3 style={{ margin: '0 0 8px', fontSize: '0.88rem' }}>
                    Active HTN Plan: {activePlan.title}
                  </h3>
                  <table>
                    <thead>
                      <tr>
                        <th>#</th>
                        <th>Stage</th>
                        <th>Status</th>
                      </tr>
                    </thead>
                    <tbody>
                      {activePlan.steps.map((st, i) => (
                        <tr key={i}>
                          <td className="num">{i + 1}</td>
                          <td>{st.label}</td>
                          <td>
                            <span
                              className={`tag ${
                                st.status === 'Completed'
                                  ? 'emerald'
                                  : st.status === 'Running'
                                  ? 'sky'
                                  : ''
                              }`}
                            >
                              {st.status}
                            </span>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}

              <div>
                <h3 style={{ margin: '0 0 8px', fontSize: '0.88rem' }}>
                  Read-Only Inventory ({active.slots.filter((s) => s.count > 0).length} occupied stacks)
                </h3>
                {active.slots.filter((s) => s.count > 0).length === 0 ? (
                  <p className="subtext">Survival inventory is currently empty or still syncing.</p>
                ) : (
                  <div className="inv-grid">
                    {active.slots
                      .filter((s) => s.count > 0)
                      .map((s) => (
                        <div key={s.slot} className="inv-slot">
                          <div className="row" style={{ justifyContent: 'space-between' }}>
                            <span className="mono">Slot {s.slot}</span>
                            <strong className="num">x{s.count}</strong>
                          </div>
                          <div className="subtext mono" style={{ marginTop: 4 }}>
                            {s.item_id.replace('minecraft:', '')}
                          </div>
                        </div>
                      ))}
                  </div>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
