import {
  DashboardSnapshot,
  LearningSnapshotDto,
  MapCellSample,
  PlayerLiveState,
} from '../api/client';

export function terrainColor(blockId: string, y: number): string {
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

export function drawWorldRadar(
  canvas: HTMLCanvasElement,
  terrain: MapCellSample[],
  snapshot: DashboardSnapshot,
  learning: LearningSnapshotDto | null,
  players: PlayerLiveState[],
  centerWorldX: number,
  centerWorldZ: number,
  zoom: number,
): void {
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

  for (const st of snapshot.storage) {
    const sx = toScreenX(st.pos.x + 0.5);
    const sz = toScreenZ(st.pos.z + 0.5);
    ctx.fillStyle = '#f59e0b';
    ctx.fillRect(sx - 3, sz - 3, 6, 6);
  }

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
}
