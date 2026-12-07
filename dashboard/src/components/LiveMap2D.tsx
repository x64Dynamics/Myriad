import React, { useEffect, useRef, useState } from 'react';
import {
  ConnectedBot,
  fetchWorldMap,
  MapCellSample,
  PlayerLiveState,
  sendCommand,
  StorageEntry,
  ZoneRecord,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  players?: PlayerLiveState[];
  zones: ZoneRecord[];
  storage: StorageEntry[];
  selectedBot?: string | null;
  onSelectBot?: (name: string) => void;
  onRefresh?: () => void;
}

function terrainColor(blockId: string, y: number): string {
  const id = blockId.toLowerCase();
  const shade = Math.max(-14, Math.min(18, (y - 64) * 2));
  let rgb: [number, number, number] = [71, 85, 105];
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

export const LiveMap2D: React.FC<Props> = ({
  bots,
  players = [],
  zones,
  storage,
  selectedBot,
  onSelectBot,
  onRefresh,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [terrain, setTerrain] = useState<MapCellSample[]>([]);
  const [zoom, setZoom] = useState(7.5);
  const [pan, setPan] = useState<{ x: number; z: number }>({ x: 0, z: 0 });
  const [hoverCoord, setHoverCoord] = useState<{ x: number; z: number } | null>(null);
  const [pingTarget, setPingTarget] = useState<{ x: number; z: number } | null>(null);
  const [dispatchNote, setDispatchNote] = useState('Click anywhere on the map to send an agent there');
  const dragRef = useRef<{ active: boolean; sx: number; sy: number; px: number; pz: number; moved: boolean }>({
    active: false,
    sx: 0,
    sy: 0,
    px: 0,
    pz: 0,
    moved: false,
  });

  const workerBots = bots.filter((b) => b.body_kind !== 'HumanClient' && b.body_kind !== 'ServerPlugin');
  const anchorEntity =
    bots.find((b) => b.bot_name === selectedBot) ??
    workerBots[0] ??
    bots[0];

  const centerWorldX = (anchorEntity?.pos.x ?? 0) + pan.x;
  const centerWorldZ = (anchorEntity?.pos.z ?? 0) + pan.z;

  useEffect(() => {
    let active = true;
    const loadTerrain = async () => {
      try {
        const cx = Math.round(centerWorldX);
        const cz = Math.round(centerWorldZ);
        const samples = await fetchWorldMap(cx, cz, 28);
        if (active && Array.isArray(samples)) {
          setTerrain(samples);
        }
      } catch {
        // Offline / preview safe
      }
    };
    void loadTerrain();
    const id = window.setInterval(() => void loadTerrain(), 4000);
    return () => {
      active = false;
      window.clearInterval(id);
    };
  }, [Math.round(centerWorldX / 6), Math.round(centerWorldZ / 6)]);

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

    ctx.fillStyle = '#0c131d';
    ctx.fillRect(0, 0, w, h);

    // Elevation-shaded real terrain blocks from VoxelWorldCache
    const blockPx = Math.max(2, Math.ceil(zoom));
    for (const c of terrain) {
      const sx = toScreenX(c.x);
      const sz = toScreenZ(c.z);
      if (sx < -blockPx || sx > w || sz < -blockPx || sz > h) continue;
      ctx.fillStyle = terrainColor(c.block_id, c.y);
      ctx.fillRect(sx, sz, blockPx, blockPx);
    }

    // Subtle chunk-aligned grid lines
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.06)';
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
    for (const z of zones) {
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
      ctx.fillStyle = '#e2e8f0';
      ctx.font = '11px Inter, sans-serif';
      ctx.fillText(z.name, rx + 5, rz + 14);
    }

    // Indexed chests
    for (const st of storage) {
      const sx = toScreenX(st.pos.x + 0.5);
      const sz = toScreenZ(st.pos.z + 0.5);
      ctx.fillStyle = '#f59e0b';
      ctx.fillRect(sx - 3, sz - 3, 6, 6);
    }

    // Destination ping ring
    if (pingTarget) {
      const tx = toScreenX(pingTarget.x + 0.5);
      const tz = toScreenZ(pingTarget.z + 0.5);
      ctx.strokeStyle = '#38bdf8';
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(tx, tz, 9, 0, Math.PI * 2);
      ctx.stroke();
    }

    // Human players
    for (const pl of players) {
      const px = toScreenX(pl.pos.x);
      const pz = toScreenZ(pl.pos.z);
      ctx.fillStyle = 'rgba(248, 250, 252, 0.95)';
      ctx.beginPath();
      ctx.arc(px, pz, 6, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = '#38bdf8';
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.fillStyle = '#f8fafc';
      ctx.font = '600 11px Inter, sans-serif';
      ctx.fillText(`${pl.name} (You)`, px + 9, pz + 4);
    }

    // Bots + FOV cones + active paths
    const colors = ['#10b981', '#38bdf8', '#f59e0b', '#fb7185'];
    bots
      .filter((b) => b.body_kind !== 'ServerPlugin')
      .forEach((bot, idx) => {
        const isHuman = bot.body_kind === 'HumanClient';
        const color = isHuman ? '#e2e8f0' : colors[idx % colors.length];
        if (!isHuman && bot.active_waypoints && bot.active_waypoints.length > 0) {
          ctx.strokeStyle = color;
          ctx.lineWidth = 2;
          ctx.setLineDash([4, 3]);
          ctx.beginPath();
          ctx.moveTo(toScreenX(bot.pos.x), toScreenZ(bot.pos.z));
          bot.active_waypoints.forEach((wp) => {
            ctx.lineTo(toScreenX(wp.pos.x + 0.5), toScreenZ(wp.pos.z + 0.5));
          });
          ctx.stroke();
          ctx.setLineDash([]);
        }

        const bx = toScreenX(bot.pos.x);
        const bz = toScreenZ(bot.pos.z);
        const yawRad = ((bot.yaw + 90) * Math.PI) / 180;
        ctx.fillStyle = isHuman ? 'rgba(226,232,240,0.14)' : 'rgba(16, 185, 129, 0.16)';
        ctx.beginPath();
        ctx.moveTo(bx, bz);
        ctx.arc(bx, bz, 26, yawRad - 0.35, yawRad + 0.35);
        ctx.closePath();
        ctx.fill();

        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.arc(bx, bz, isHuman ? 5 : 6, 0, Math.PI * 2);
        ctx.fill();

        ctx.fillStyle = '#edf2f7';
        ctx.font = '600 11.5px Inter, sans-serif';
        ctx.fillText(`${bot.bot_name}${isHuman ? '' : ` · ${bot.role.preset_name}`}`, bx + 9, bz + 4);
      });

    // Compass rose overlay top-right
    ctx.fillStyle = 'rgba(7, 11, 17, 0.72)';
    ctx.fillRect(w - 58, 10, 48, 22);
    ctx.strokeStyle = 'rgba(255,255,255,0.15)';
    ctx.strokeRect(w - 58, 10, 48, 22);
    ctx.fillStyle = '#38bdf8';
    ctx.font = '600 11px JetBrains Mono, monospace';
    ctx.fillText('N ▲', w - 44, 25);
  }, [bots, players, zones, storage, terrain, zoom, centerWorldX, centerWorldZ, pingTarget]);

  const clientPointToWorld = (clientX: number, clientY: number) => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const px = ((clientX - rect.left) / rect.width) * canvas.width;
    const py = ((clientY - rect.top) / rect.height) * canvas.height;
    const wx = Math.round(centerWorldX + (px - canvas.width / 2) / zoom);
    const wz = Math.round(centerWorldZ + (py - canvas.height / 2) / zoom);
    return { x: wx, z: wz };
  };

  const handleCanvasClick = async (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (dragRef.current.moved) return;
    const pt = clientPointToWorld(e.clientX, e.clientY);
    if (!pt) return;
    setPingTarget(pt);
    const cell = terrain.find((c) => c.x === pt.x && c.z === pt.z);
    const wy = cell ? cell.y + 1 : Math.round(anchorEntity?.pos.y ?? 64);
    const targetBot =
      workerBots.find((b) => b.bot_name === selectedBot)?.bot_name ?? workerBots[0]?.bot_name;
    const cmd = targetBot ? `${targetBot} go to ${pt.x} ${wy} ${pt.z}` : `go to ${pt.x} ${wy} ${pt.z}`;
    setDispatchNote(`Dispatched: "${cmd}"`);
    await sendCommand(cmd);
    onRefresh?.();
  };

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2>Tactical 2D World Map</h2>
          <div className="subtext">
            {hoverCoord ? `Cursor: (${hoverCoord.x}, ${hoverCoord.z}) · ` : ''}
            {dispatchNote}
          </div>
        </div>
        <div className="row">
          {workerBots.length > 0 && onSelectBot && (
            <select
              aria-label="Target bot on map"
              value={workerBots.find((b) => b.bot_name === selectedBot)?.bot_name ?? workerBots[0]?.bot_name ?? ''}
              onChange={(e) => onSelectBot(e.target.value)}
            >
              {workerBots.map((b) => (
                <option key={b.bot_id} value={b.bot_name}>
                  Route: {b.bot_name}
                </option>
              ))}
            </select>
          )}
          <button className="secondary" onClick={() => setZoom((z) => Math.max(3, z - 2))}>
            −
          </button>
          <button className="secondary" onClick={() => setZoom((z) => Math.min(20, z + 2))}>
            +
          </button>
          <button
            className="secondary"
            onClick={() => {
              setPan({ x: 0, z: 0 });
              setZoom(7.5);
            }}
          >
            Center
          </button>
        </div>
      </div>

      <canvas
        ref={canvasRef}
        width={680}
        height={320}
        className="map-canvas"
        onMouseDown={(e) => {
          dragRef.current = {
            active: true,
            sx: e.clientX,
            sy: e.clientY,
            px: pan.x,
            pz: pan.z,
            moved: false,
          };
        }}
        onMouseMove={(e) => {
          const pt = clientPointToWorld(e.clientX, e.clientY);
          if (pt) setHoverCoord(pt);
          if (dragRef.current.active) {
            const dx = e.clientX - dragRef.current.sx;
            const dy = e.clientY - dragRef.current.sy;
            if (Math.hypot(dx, dy) > 5) {
              dragRef.current.moved = true;
              setPan({
                x: dragRef.current.px - dx / zoom,
                z: dragRef.current.pz - dy / zoom,
              });
            }
          }
        }}
        onMouseUp={() => {
          dragRef.current.active = false;
        }}
        onClick={(e) => void handleCanvasClick(e)}
      />

      <div className="map-legend">
        <span className="legend-item">
          <span className="legend-dot" style={{ background: '#f8fafc', border: '1px solid #38bdf8' }} /> Player
        </span>
        <span className="legend-item">
          <span className="legend-dot" style={{ background: '#10b981' }} /> Active Agents
        </span>
        <span className="legend-item">
          <span className="legend-dot" style={{ background: '#f59e0b' }} /> Chests
        </span>
        <span className="legend-item">
          <span className="legend-dot" style={{ background: '#ef4444' }} /> Protected Zones
        </span>
        <span className="legend-item">Drag to pan · Click terrain to route bot</span>
      </div>
    </div>
  );
};
