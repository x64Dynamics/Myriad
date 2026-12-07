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

interface Props {
  snapshot: DashboardSnapshot;
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
  onRefresh: () => void;
}

function terrainColor(blockId: string, y: number): string {
  const id = blockId.toLowerCase();
  const shade = Math.max(-14, Math.min(18, (y - 64) * 2));
  let rgb: [number, number, number] = [68, 82, 98];
  if (id.includes('grass_block')) rgb = [62, 118, 46];
  else if (id.includes('leaves')) rgb = [38, 96, 34];
  else if (id.includes('_log') || id.includes('planks')) rgb = [122, 86, 52];
  else if (id.includes('water')) rgb = [37, 99, 235];
  else if (id.includes('sand')) rgb = [194, 174, 108];
  else if (id.includes('snow') || id.includes('ice')) rgb = [203, 213, 225];
  else if (id.includes('lava')) rgb = [234, 88, 12];
  else if (id.includes('ore')) rgb = [95, 116, 135];
  else if (id.includes('dirt')) rgb = [94, 67, 46];
  const r = Math.max(0, Math.min(255, rgb[0] + shade));
  const g = Math.max(0, Math.min(255, rgb[1] + shade));
  const b = Math.max(0, Math.min(255, rgb[2] + shade));
  return `rgb(${r}, ${g}, ${b})`;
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
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const w = canvas.width;
    const h = canvas.height;
    const cx = w / 2;
    const cy = h / 2;
    const toScreenX = (wx: number) => cx + (wx - centerWorldX) * zoom;
    const toScreenZ = (wz: number) => cy + (wz - centerWorldZ) * zoom;

    ctx.fillStyle = '#090d12';
    ctx.fillRect(0, 0, w, h);

    const blockPx = Math.max(2, Math.ceil(zoom));
    for (const c of terrain) {
      const sx = toScreenX(c.x);
      const sz = toScreenZ(c.z);
      if (sx < -blockPx || sx > w || sz < -blockPx || sz > h) continue;
      ctx.fillStyle = terrainColor(c.block_id, c.y);
      ctx.fillRect(sx, sz, blockPx, blockPx);
    }

    // Subtle chunk lines
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.05)';
    ctx.lineWidth = 1;
    const minGx = Math.floor((centerWorldX - w / (2 * zoom)) / 16) * 16;
    const maxGx = Math.ceil((centerWorldX + w / (2 * zoom)) / 16) * 16;
    for (let gx = minGx; gx <= maxGx; gx += 16) {
      const px = toScreenX(gx);
      ctx.beginPath();
      ctx.moveTo(px, 0);
      ctx.lineTo(px, h);
      ctx.stroke();
    }
    const minGz = Math.floor((centerWorldZ - h / (2 * zoom)) / 16) * 16;
    const maxGz = Math.ceil((centerWorldZ + h / (2 * zoom)) / 16) * 16;
    for (let gz = minGz; gz <= maxGz; gz += 16) {
      const py = toScreenZ(gz);
      ctx.beginPath();
      ctx.moveTo(0, py);
      ctx.lineTo(w, py);
      ctx.stroke();
    }

    // Zones
    for (const z of snapshot.zones) {
      const minX = Math.min(z.min.x, z.max.x);
      const maxX = Math.max(z.min.x, z.max.x);
      const minZ = Math.min(z.min.z, z.max.z);
      const maxZ = Math.max(z.min.z, z.max.z);
      const rx = toScreenX(minX);
      const rz = toScreenZ(minZ);
      const rw = (maxX - minX + 1) * zoom;
      const rh = (maxZ - minZ + 1) * zoom;
      ctx.fillStyle = z.kind === 'protected' ? 'rgba(239, 68, 68, 0.14)' : 'rgba(56, 189, 248, 0.12)';
      ctx.strokeStyle = z.kind === 'protected' ? '#ef4444' : '#38bdf8';
      ctx.fillRect(rx, rz, rw, rh);
      ctx.strokeRect(rx, rz, rw, rh);
      ctx.fillStyle = '#e6edf3';
      ctx.font = '11px Inter, sans-serif';
      ctx.fillText(z.name, rx + 5, rz + 14);
    }

    // Spatial mistakes overlay
    if (learning) {
      for (const fail of learning.failures.slice(0, 12)) {
        const fx = toScreenX(fail.pos.x + 0.5);
        const fz = toScreenZ(fail.pos.z + 0.5);
        ctx.strokeStyle = '#ef4444';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(fx, fz, 7, 0, Math.PI * 2);
        ctx.stroke();
      }
    }

    // Indexed chests
    for (const st of snapshot.storage) {
      const sx = toScreenX(st.pos.x + 0.5);
      const sz = toScreenZ(st.pos.z + 0.5);
      ctx.fillStyle = '#f59e0b';
      ctx.fillRect(sx - 3, sz - 3, 6, 6);
    }

    // Human players
    for (const pl of players) {
      const px = toScreenX(pl.pos.x);
      const pz = toScreenZ(pl.pos.z);
      ctx.fillStyle = '#f8fafc';
      ctx.beginPath();
      ctx.arc(px, pz, 5.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = '#38bdf8';
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.fillStyle = '#f8fafc';
      ctx.font = '600 11px Inter, sans-serif';
      ctx.fillText(`${pl.name}`, px + 8, pz + 4);
    }

    // Bots + planned paths (emerald / sky / amber palette, zero purple)
    const palette = ['#10b981', '#38bdf8', '#f59e0b', '#fb7185'];
    snapshot.bots.forEach((b, idx) => {
      const bx = toScreenX(b.pos.x);
      const bz = toScreenZ(b.pos.z);
      const col = b.body_kind === 'HumanClient' ? '#f8fafc' : palette[idx % palette.length];
      if (b.active_waypoints && b.active_waypoints.length > 0) {
        ctx.strokeStyle = col;
        ctx.lineWidth = 2;
        ctx.setLineDash([4, 4]);
        ctx.beginPath();
        ctx.moveTo(bx, bz);
        for (const wp of b.active_waypoints) {
          ctx.lineTo(toScreenX(wp.pos.x + 0.5), toScreenZ(wp.pos.z + 0.5));
        }
        ctx.stroke();
        ctx.setLineDash([]);
      }
      ctx.fillStyle = col;
      ctx.beginPath();
      ctx.arc(bx, bz, 5, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#e6edf3';
      ctx.font = '600 11px Inter, sans-serif';
      ctx.fillText(b.bot_name, bx + 8, bz + 4);
    });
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
