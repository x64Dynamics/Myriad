import React, { useEffect, useRef } from 'react';
import { ConnectedBot, StorageEntry, ZoneRecord } from '../api/client';

interface Props {
  bots: ConnectedBot[];
  zones: ZoneRecord[];
  storage: StorageEntry[];
}

export const LiveMap2D: React.FC<Props> = ({ bots, zones, storage }) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const w = canvas.width;
    const h = canvas.height;
    const scale = 7;
    const cx = w / 2;
    const cy = h / 2;

    ctx.fillStyle = '#090d14';
    ctx.fillRect(0, 0, w, h);

    // Grid
    ctx.strokeStyle = '#172133';
    ctx.lineWidth = 1;
    for (let gx = -32; gx <= 32; gx += 8) {
      const px = cx + gx * scale;
      ctx.beginPath();
      ctx.moveTo(px, 0);
      ctx.lineTo(px, h);
      ctx.stroke();
    }
    for (let gz = -32; gz <= 32; gz += 8) {
      const py = cy + gz * scale;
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
      const rx = cx + minX * scale;
      const rz = cy + minZ * scale;
      const rw = (maxX - minX + 1) * scale;
      const rh = (maxZ - minZ + 1) * scale;
      ctx.fillStyle = z.kind === 'protected' ? 'rgba(248, 113, 113, 0.16)' : 'rgba(56, 189, 248, 0.12)';
      ctx.strokeStyle = z.kind === 'protected' ? '#f87171' : '#38bdf8';
      ctx.fillRect(rx, rz, rw, rh);
      ctx.strokeRect(rx, rz, rw, rh);
      ctx.fillStyle = '#cbd5e1';
      ctx.font = '11px sans-serif';
      ctx.fillText(z.name, rx + 4, rz + 13);
    }

    // Indexed chests
    for (const st of storage) {
      const sx = cx + st.pos.x * scale;
      const sz = cy + st.pos.z * scale;
      ctx.fillStyle = '#fbbf24';
      ctx.fillRect(sx - 3, sz - 3, 6, 6);
    }

    // Bots + active MyriadNav paths
    const colors = ['#34d399', '#38bdf8', '#a78bfa', '#f472b6'];
    bots.forEach((bot, idx) => {
      const color = colors[idx % colors.length];
      if (bot.active_waypoints && bot.active_waypoints.length > 1) {
        ctx.strokeStyle = color;
        ctx.lineWidth = 2;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        bot.active_waypoints.forEach((wp, i) => {
          const px = cx + wp.pos.x * scale;
          const pz = cy + wp.pos.z * scale;
          if (i === 0) ctx.moveTo(px, pz);
          else ctx.lineTo(px, pz);
        });
        ctx.stroke();
        ctx.setLineDash([]);
      }

      const bx = cx + bot.pos.x * scale;
      const bz = cy + bot.pos.z * scale;
      ctx.fillStyle = color;
      ctx.beginPath();
      ctx.arc(bx, bz, 6, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = '#f8fafc';
      ctx.font = 'bold 12px sans-serif';
      ctx.fillText(`${bot.bot_name} (${bot.role.preset_name})`, bx + 9, bz + 4);
    });
  }, [bots, zones, storage]);

  return (
    <div className="card">
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <h2>Live 2D Base & MyriadNav Map</h2>
        <span className="pill">Blue: Base | Red: Protected | Gold: Chests | Dashed: Active Path</span>
      </div>
      <canvas
        ref={canvasRef}
        width={620}
        height={320}
        style={{ width: '100%', height: 'auto', borderRadius: 8, border: '1px solid #253247' }}
      />
    </div>
  );
};
