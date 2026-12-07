import React, { useEffect, useState } from 'react';
import {
  fetchLearning,
  fetchNeural,
  LearningSnapshotDto,
  NeuralSnapshotDto,
} from '../api/client';
import { NeuralPanel } from './NeuralPanel';

export const LearningView: React.FC = () => {
  const [data, setData] = useState<LearningSnapshotDto | null>(null);
  const [neural, setNeural] = useState<NeuralSnapshotDto | null>(null);
  const [error, setError] = useState('');

  const reload = async () => {
    try {
      const [snap, nsnap] = await Promise.all([
        fetchLearning(),
        fetchNeural().catch(() => null),
      ]);
      setData(snap);
      if (nsnap) setNeural(nsnap);
      setError('');
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Unable to fetch /api/learning');
    }
  };

  useEffect(() => {
    void reload();
    const id = window.setInterval(() => void reload(), 5000);
    return () => window.clearInterval(id);
  }, []);

  return (
    <div className="stack-col">
      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Continuous Adaptation &amp; Neural Learning</h2>
            <p className="subtext">
              Live neural Actor-Critic policy weights, IntentNet classification, workflow macros, trails, and mistake avoidance.
            </p>
          </div>
          <button type="button" onClick={() => void reload()}>
            Refresh Memory
          </button>
        </div>
        {error && <p className="tag rose">{error}</p>}
      </div>

      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">Trail Nodes</div>
          <div className="kpi-value">{data?.total_trails ?? 0}</div>
          <div className="kpi-meta">Discounted edges in A* pathfinding</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Player Observations</div>
          <div className="kpi-value">{data?.observations.length ?? 0}</div>
          <div className="kpi-meta">Break, interact, and movement samples</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Induced Macros</div>
          <div className="kpi-value">{data?.macros.length ?? 0}</div>
          <div className="kpi-meta">Recurring multi-step player habits</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Spatial Penalties</div>
          <div className="kpi-value">{data?.active_penalties ?? 0}</div>
          <div className="kpi-meta">Active hazard &amp; stall avoidance zones</div>
        </div>
      </div>

      <NeuralPanel neural={neural} />

      <div className="split-even">
        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Learned Workflow Macros</h2>
              <p className="subtext">Automatically extracted recurring player action sequences.</p>
            </div>
            <span className="tag emerald num">{data?.macros.length ?? 0}</span>
          </div>
          {!data || data.macros.length === 0 ? (
            <p className="subtext">No player workflow transitions observed yet.</p>
          ) : (
            <table>
              <thead>
                <tr>
                  <th>Pattern</th>
                  <th>Trigger Context</th>
                  <th>Support</th>
                </tr>
              </thead>
              <tbody>
                {data.macros.map((m) => (
                  <tr key={m.macro_key}>
                    <td className="mono">{m.macro_key}</td>
                    <td className="mono">{m.trigger_context}</td>
                    <td>
                      <span className="tag emerald num">x{m.support_count}</span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>

        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Mistake &amp; Obstacle Memory</h2>
              <p className="subtext">Locations where agents stalled, failed, or took fatal damage.</p>
            </div>
            <span className="tag rose num">{data?.failures.length ?? 0}</span>
          </div>
          {!data || data.failures.length === 0 ? (
            <p className="subtext">Zero navigation stalls or fatal mistakes recorded.</p>
          ) : (
            <table>
              <thead>
                <tr>
                  <th>Agent</th>
                  <th>Location</th>
                  <th>Reason</th>
                  <th>Penalty</th>
                </tr>
              </thead>
              <tbody>
                {data.failures.map((f) => (
                  <tr key={f.id}>
                    <td><strong>{f.bot_name}</strong></td>
                    <td className="mono num">
                      ({f.pos.x}, {f.pos.y}, {f.pos.z})
                    </td>
                    <td>{f.reason}</td>
                    <td>
                      <span className="tag amber num">+{f.penalty.toFixed(0)}</span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </div>

      <div className="split-even">
        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Discovered Player Landmarks</h2>
              <p className="subtext">Chests, barrels, workbenches, and machines indexed from human interactions.</p>
            </div>
            <span className="tag sky num">{data?.landmarks.length ?? 0}</span>
          </div>
          {!data || data.landmarks.length === 0 ? (
            <p className="subtext">No storage or crafting landmarks observed yet.</p>
          ) : (
            <table>
              <thead>
                <tr>
                  <th>Kind</th>
                  <th>Label</th>
                  <th>Coordinates</th>
                </tr>
              </thead>
              <tbody>
                {data.landmarks.map((lm, i) => (
                  <tr key={`${lm.kind}-${i}`}>
                    <td><span className="tag sky">{lm.kind}</span></td>
                    <td className="mono">{lm.label}</td>
                    <td className="mono num">
                      ({lm.pos.x}, {lm.pos.y}, {lm.pos.z})
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>

        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Recent Player Observations</h2>
              <p className="subtext">Live telemetry feed from human players in-world.</p>
            </div>
          </div>
          {!data || data.observations.length === 0 ? (
            <p className="subtext">Waiting for player interactions or block breaks.</p>
          ) : (
            <table>
              <thead>
                <tr>
                  <th>Player</th>
                  <th>Action</th>
                  <th>Detail</th>
                  <th>Pos</th>
                </tr>
              </thead>
              <tbody>
                {data.observations.slice(0, 14).map((obs) => (
                  <tr key={obs.id}>
                    <td><strong>{obs.player_name}</strong></td>
                    <td><span className="tag">{obs.kind}</span></td>
                    <td className="mono">{obs.detail.replace('minecraft:', '')}</td>
                    <td className="mono num">
                      {obs.pos.x},{obs.pos.y},{obs.pos.z}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </div>
    </div>
  );
};
