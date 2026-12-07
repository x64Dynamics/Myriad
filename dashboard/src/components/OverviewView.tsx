import React, { useEffect, useRef, useState } from 'react';
import {
  DashboardSnapshot,
  fetchLearning,
  fetchWorldMap,
  LearningSnapshotDto,
  MapCellSample,
  resolveApproval,
  sendCommand,
} from '../api/client';
import { drawWorldRadar } from './terrainRadar';

interface Props {
  snapshot: DashboardSnapshot;
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
  onRefresh: () => void;
}

export const OverviewView: React.FC<Props> = ({
  snapshot,
  selectedBot,
  onSelectBot,
  onRefresh,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [terrain, setTerrain] = useState<MapCellSample[]>([]);
  const [learning, setLearning] = useState<LearningSnapshotDto | null>(null);
  const [zoom, setZoom] = useState(7.5);
  const [hoverCoord, setHoverCoord] = useState<{ x: number; z: number } | null>(null);
  const [mapHint, setMapHint] = useState('Click on the terrain radar to dispatch an autonomous waypoint.');

  const workerBots = snapshot.bots.filter(
    (b) => b.body_kind !== 'HumanClient' && b.body_kind !== 'ServerPlugin',
  );
  const players = snapshot.players ?? [];
  const anchor =
    snapshot.bots.find((b) => b.bot_name === selectedBot) ??
    workerBots[0] ??
    snapshot.bots[0];
  const centerWorldX = anchor?.pos.x ?? 0;
  const centerWorldZ = anchor?.pos.z ?? 0;

  useEffect(() => {
    let active = true;
    const load = async () => {
      try {
        const [cells, learn] = await Promise.all([
          fetchWorldMap(Math.round(centerWorldX), Math.round(centerWorldZ), 28),
          fetchLearning().catch(() => null),
        ]);
        if (!active) return;
        if (Array.isArray(cells)) setTerrain(cells);
        if (learn) setLearning(learn);
      } catch {
        // Offline safe
      }
    };
    void load();
    const t = window.setInterval(() => void load(), 4500);
    return () => {
      active = false;
      window.clearInterval(t);
    };
  }, [Math.round(centerWorldX / 8), Math.round(centerWorldZ / 8)]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    drawWorldRadar(canvas, terrain, snapshot, learning, players, centerWorldX, centerWorldZ, zoom);
  }, [terrain, snapshot, learning, zoom, centerWorldX, centerWorldZ, players]);

  const toWorldCoords = (ev: React.MouseEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const scaleX = canvas.width / Math.max(1, rect.width);
    const scaleY = canvas.height / Math.max(1, rect.height);
    const px = (ev.clientX - rect.left) * scaleX;
    const py = (ev.clientY - rect.top) * scaleY;
    return {
      x: Math.round(centerWorldX + (px - canvas.width / 2) / zoom),
      z: Math.round(centerWorldZ + (py - canvas.height / 2) / zoom),
    };
  };

  const pendingApprovals = (snapshot.pending_approvals ?? []).filter((a) => a.status === 'pending');
  const activePlans = (snapshot.htn_plans ?? []).slice(0, 6);

  return (
    <div className="stack-col">
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">Active Agents</div>
          <div className="kpi-value">{workerBots.length}</div>
          <div className="kpi-meta">{players.length} human players online</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Learned Trails</div>
          <div className="kpi-value">{learning?.total_trails ?? 0}</div>
          <div className="kpi-meta">{learning?.macros.length ?? 0} induced player macros</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Modpack Recipes</div>
          <div className="kpi-value">{snapshot.recipe_count}</div>
          <div className="kpi-meta">{snapshot.storage.length} indexed container entries</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">World Sections</div>
          <div className="kpi-value">{snapshot.loaded_sections}</div>
          <div className="kpi-meta">Profile: {snapshot.autonomy_profile}</div>
        </div>
      </div>

      {pendingApprovals.length > 0 && (
        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Pending Safety Approvals</h2>
              <p className="subtext">High-cost crafting or resource actions waiting for confirmation.</p>
            </div>
            <span className="tag amber num">{pendingApprovals.length} waiting</span>
          </div>
          <table>
            <thead>
              <tr>
                <th>Requester</th>
                <th>Action Summary</th>
                <th>Item</th>
                <th>Decision</th>
              </tr>
            </thead>
            <tbody>
              {pendingApprovals.map((ap) => (
                <tr key={ap.approval_id}>
                  <td><strong>{ap.requester}</strong></td>
                  <td>{ap.action_summary}</td>
                  <td className="mono">{ap.qty}x {ap.item_id}</td>
                  <td>
                    <div className="row">
                      <button
                        type="button"
                        className="primary"
                        onClick={async () => {
                          await resolveApproval(ap.approval_id, true);
                          onRefresh();
                        }}
                      >
                        Approve
                      </button>
                      <button
                        type="button"
                        className="danger"
                        onClick={async () => {
                          await resolveApproval(ap.approval_id, false);
                          onRefresh();
                        }}
                      >
                        Deny
                      </button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      <div className="split-main">
        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Live World &amp; Trajectory Radar</h2>
              <p className="subtext">{mapHint}</p>
            </div>
            <div className="row">
              {hoverCoord && (
                <span className="tag mono num">
                  X:{hoverCoord.x} Z:{hoverCoord.z}
                </span>
              )}
              <button type="button" onClick={() => setZoom((z) => Math.min(18, z + 2))}>
                Zoom +
              </button>
              <button type="button" onClick={() => setZoom((z) => Math.max(3, z - 2))}>
                Zoom -
              </button>
            </div>
          </div>

          <canvas
            ref={canvasRef}
            width={720}
            height={420}
            className="map-canvas"
            onMouseMove={(e) => setHoverCoord(toWorldCoords(e))}
            onClick={async (e) => {
              const wc = toWorldCoords(e);
              if (!wc) return;
              const targetBot =
                workerBots.find((b) => b.bot_name === selectedBot)?.bot_name ?? workerBots[0]?.bot_name;
              const wy = Math.round(anchor?.pos.y ?? 64);
              const cmd = targetBot
                ? `${targetBot} go to ${wc.x} ${wy} ${wc.z}`
                : `go to ${wc.x} ${wy} ${wc.z}`;
              setMapHint(`Dispatched autonomous waypoint: "${cmd}"`);
              await sendCommand(cmd);
              onRefresh();
            }}
          />

          <div className="row">
            {workerBots.map((b) => (
              <button
                key={b.bot_id}
                type="button"
                className={b.bot_name === selectedBot ? 'primary' : ''}
                onClick={() => onSelectBot(b.bot_name)}
              >
                {b.bot_name} ({Math.round(b.pos.x)}, {Math.round(b.pos.z)})
              </button>
            ))}
          </div>
        </div>

        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Active HTN Task Plans</h2>
              <p className="subtext">Live multi-stage goal execution and waypoint progress.</p>
            </div>
            <span className="tag sky num">{activePlans.length} plans</span>
          </div>
          {activePlans.length === 0 ? (
            <p className="subtext">No HTN tasks queued yet. Issue a natural directive from Command &amp; Chat.</p>
          ) : (
            <div className="stack-col">
              {activePlans.map((plan) => (
                <div
                  key={plan.plan_id}
                  style={{
                    padding: '10px 12px',
                    borderRadius: 7,
                    border: '1px solid var(--border)',
                    background: 'var(--bg)',
                  }}
                >
                  <div className="row" style={{ justifyContent: 'space-between' }}>
                    <strong>{plan.bot_name}: {plan.title}</strong>
                    <span className={`tag ${plan.status === 'completed' ? 'emerald' : 'sky'}`}>
                      {plan.status}
                    </span>
                  </div>
                  <div className="subtext num" style={{ marginTop: 6 }}>
                    Step {Math.min(plan.current_step + 1, plan.steps.length)}/{plan.steps.length}:{' '}
                    {plan.steps[plan.current_step]?.label ?? 'Completed'}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
