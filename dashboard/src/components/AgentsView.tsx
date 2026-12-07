import React, { useState } from 'react';
import {
  ConnectedBot,
  disconnectBot,
  HtnPlanDto,
  sendBotAction,
  spawnProtocolBot,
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

export const AgentsView: React.FC<Props> = ({
  bots,
  htnPlans,
  selectedBot,
  onSelectBot,
  onRefresh,
}) => {
  const workers = bots.filter((b) => b.body_kind !== 'HumanClient' && b.body_kind !== 'ServerPlugin');
  const coord = bots.find((b) => b.body_kind === 'ServerPlugin');
  const active =
    workers.find((b) => b.bot_name === selectedBot) ??
    workers[0] ??
    bots.find((b) => b.bot_name === selectedBot) ??
    bots[0] ??
    null;

  const [fakeName, setFakeName] = useState('Kyro');
  const [fakeRole, setFakeRole] = useState('scout');
  const [protoName, setProtoName] = useState('ScoutProto');
  const [protoAddr, setProtoAddr] = useState('127.0.0.1:25565');
  const [notice, setNotice] = useState('');

  const activePlan = active
    ? htnPlans.find((p) => p.bot_name === active.bot_name && p.status === 'running') ??
      htnPlans.find((p) => p.bot_name === active.bot_name)
    : undefined;

  const hasElytra =
    active?.slots.some((s) => s.count > 0 && s.item_id.includes('elytra')) ?? false;
  const hasRockets =
    active?.slots.some((s) => s.count > 0 && s.item_id.includes('firework_rocket')) ?? false;

  const spawnFake = async (e: React.FormEvent) => {
    e.preventDefault();
    const target = coord?.bot_name ?? bots[0]?.bot_name;
    if (!target) {
      setNotice('No connected host coordinator found.');
      return;
    }
    await sendBotAction(target, 'session.spawn_fake_player', {
      name: fakeName.trim() || 'Kyro',
      role: fakeRole,
    });
    setNotice(`Spawned FakePlayer ${fakeName.trim() || 'Kyro'} [${fakeRole}]`);
    onRefresh();
  };

  const spawnProto = async (e: React.FormEvent) => {
    e.preventDefault();
    await spawnProtocolBot({
      bot_name: protoName.trim() || 'ScoutProto',
      role: fakeRole,
      mc_addr: protoAddr.trim() || '127.0.0.1:25565',
      mc_version: '1.21.1',
    });
    setNotice(`Dispatched Protocol Bot ${protoName.trim() || 'ScoutProto'} -> ${protoAddr}`);
    onRefresh();
  };

  return (
    <div className="stack-col">
      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Deploy Autonomous Agents</h2>
            <p className="subtext">Spawn server FakePlayers or headless protocol workers without leaving the cockpit.</p>
          </div>
          {notice && <span className="tag emerald">{notice}</span>}
        </div>
        <div className="row">
          <form onSubmit={spawnFake} className="row" style={{ flex: 1 }}>
            <input
              value={fakeName}
              onChange={(e) => setFakeName(e.target.value)}
              placeholder="FakePlayer Name"
              aria-label="FakePlayer Name"
              style={{ width: 135 }}
            />
            <select value={fakeRole} onChange={(e) => setFakeRole(e.target.value)} aria-label="Agent Role">
              {ROLE_PRESETS.map((r) => (
                <option key={r} value={r}>
                  {r}
                </option>
              ))}
            </select>
            <button type="submit" className="primary">
              Spawn FakePlayer
            </button>
          </form>

          <form onSubmit={spawnProto} className="row">
            <input
              value={protoName}
              onChange={(e) => setProtoName(e.target.value)}
              placeholder="Protocol Bot Name"
              aria-label="Protocol Bot Name"
              style={{ width: 135 }}
            />
            <input
              value={protoAddr}
              onChange={(e) => setProtoAddr(e.target.value)}
              placeholder="127.0.0.1:25565"
              aria-label="Server Address"
              style={{ width: 150 }}
            />
            <button type="submit">Spawn Protocol Bot</button>
          </form>
        </div>
      </div>

      <div className="master-detail">
        <div className="panel">
          <div className="panel-head">
            <h2>Connected Squad ({bots.length})</h2>
          </div>
          <div className="stack-col">
            {bots.length === 0 && <p className="subtext">No agents connected yet.</p>}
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
                    {b.paused ? 'Paused' : b.body_kind}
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
                    {active.body_kind} · {active.mc_version} ({active.loader}) · {active.dimension}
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
                        Despawn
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
                  <p className="subtext">No items reported yet.</p>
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
