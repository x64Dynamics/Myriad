import React, { useState } from 'react';
import { addZone, triggerSync, uploadSchematic, ZoneRecord } from '../api/client';

interface Props {
  zones: ZoneRecord[];
  onRefresh: () => void;
}

export const ZoneAndSyncPanel: React.FC<Props> = ({ zones, onRefresh }) => {
  const [zoneName, setZoneName] = useState('QuarryNorth');
  const [zoneKind, setZoneKind] = useState('protected');
  const [syncResult, setSyncResult] = useState<string>('');
  const [schemStatus, setSchemStatus] = useState<string>('');

  return (
    <div className="split-even">
      <div className="card">
        <div className="card-header">
          <div>
            <h2>Zones &amp; Safety Boundaries</h2>
            <p className="subtext">Protect home bases from breaking or designate work/quarry volumes.</p>
          </div>
          <span className="tag">{zones.length} zones</span>
        </div>
        <div className="row">
          <input value={zoneName} onChange={(e) => setZoneName(e.target.value)} placeholder="Zone name" />
          <select value={zoneKind} onChange={(e) => setZoneKind(e.target.value)}>
            <option value="protected">Protected (Never Break)</option>
            <option value="base">Base Storage</option>
            <option value="work">Work / Quarry Zone</option>
          </select>
          <button
            className="primary"
            onClick={async () => {
              await addZone({
                name: zoneName,
                kind: zoneKind,
                dimension: 'minecraft:overworld',
                min: { x: -10, y: 60, z: -10 },
                max: { x: 10, y: 80, z: 10 },
              });
              onRefresh();
            }}
          >
            Save Zone
          </button>
        </div>

        {zones.length === 0 ? (
          <p className="subtext">No safety or work zones defined yet.</p>
        ) : (
          <table>
            <thead>
              <tr>
                <th>Zone</th>
                <th>Kind</th>
                <th>Bounds</th>
              </tr>
            </thead>
            <tbody>
              {zones.map((z) => (
                <tr key={z.name}>
                  <td><strong>{z.name}</strong></td>
                  <td>
                    <span className={`tag ${z.kind === 'protected' ? 'amber' : 'sky'}`}>
                      {z.kind}
                    </span>
                  </td>
                  <td className="mono">
                    ({z.min.x}, {z.min.y}, {z.min.z}) → ({z.max.x}, {z.max.y}, {z.max.z})
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2>Schematics &amp; Google Drive Cloud Sync</h2>
            <p className="subtext">Validate build schematics and synchronize state snapshots.</p>
          </div>
        </div>
        <div className="row">
          <button
            className="secondary"
            onClick={async () => {
              const demoBp = JSON.stringify({
                name: 'sorter_slice',
                size: { x: 1, y: 2, z: 2 },
                blocks: [
                  { rel_pos: { x: 0, y: 0, z: 0 }, block_id: 'minecraft:chest', facing: 'South', delay: 1, subtract_mode: false },
                  { rel_pos: { x: 0, y: 1, z: 0 }, block_id: 'minecraft:hopper', facing: 'South', delay: 1, subtract_mode: false },
                ],
              });
              const res = await uploadSchematic('sorter_slice.json', demoBp, { x: 10, y: 64, z: 10 });
              setSchemStatus(`Loaded blueprint with ${res.step_count} ordered build steps`);
              onRefresh();
            }}
          >
            Test Schematic Build Plan
          </button>
          <button
            className="primary"
            onClick={async () => {
              const r = await triggerSync();
              setSyncResult(
                `Synced! Uploaded: ${r.uploaded.length}, Downloaded: ${r.downloaded.length}, Conflicts: ${r.conflicts.length}`,
              );
            }}
          >
            Sync Now (Drive / Mirror)
          </button>
        </div>
        {schemStatus && <span className="tag sky">{schemStatus}</span>}
        {syncResult && <span className="tag emerald">{syncResult}</span>}
      </div>
    </div>
  );
};
