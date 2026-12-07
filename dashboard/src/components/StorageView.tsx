import React, { useState } from 'react';
import {
  addStockRule,
  addZone,
  StockRule,
  StorageEntry,
  triggerSync,
  ZoneRecord,
} from '../api/client';

interface Props {
  storage: StorageEntry[];
  stockRules: StockRule[];
  zones: ZoneRecord[];
  onRefresh: () => void;
}

export const StorageView: React.FC<Props> = ({
  storage,
  stockRules,
  zones,
  onRefresh,
}) => {
  const [query, setQuery] = useState('');
  const [ruleItem, setRuleItem] = useState('minecraft:torch');
  const [ruleQty, setRuleQty] = useState(128);
  const [zoneName, setZoneName] = useState('QuarrySector');
  const [zoneKind, setZoneKind] = useState('protected');
  const [syncMsg, setSyncMsg] = useState('');

  const filtered = storage.filter((entry) => {
    const q = query.trim().toLowerCase();
    if (!q) return true;
    return (
      entry.item_id.toLowerCase().includes(q) ||
      entry.label.toLowerCase().includes(q) ||
      entry.category.toLowerCase().includes(q) ||
      entry.mod_id.toLowerCase().includes(q)
    );
  });

  return (
    <div className="stack-col">
      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Indexed Chest &amp; Container Network</h2>
            <p className="subtext">Aggregated live counts across discovered chests, barrels, and shulkers.</p>
          </div>
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter items, chest labels, or mods..."
            style={{ width: 260 }}
          />
        </div>
        {filtered.length === 0 ? (
          <p className="subtext">No storage entries matched your filter.</p>
        ) : (
          <table>
            <thead>
              <tr>
                <th>Item</th>
                <th>Count</th>
                <th>Category</th>
                <th>Container</th>
                <th>Location</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((s) => (
                <tr key={`${s.container_id}-${s.item_id}`}>
                  <td className="mono">{s.item_id}</td>
                  <td><strong className="num">{s.count}</strong></td>
                  <td><span className="tag">{s.category}</span></td>
                  <td>{s.label}</td>
                  <td className="mono num">
                    ({s.pos.x}, {s.pos.y}, {s.pos.z})
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="split-even">
        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Automated Stock Rules</h2>
              <p className="subtext">Minimum reserves maintained by idle crafters and gatherers.</p>
            </div>
            <span className="tag emerald num">{stockRules.length} rules</span>
          </div>
          <form
            className="row"
            onSubmit={async (e) => {
              e.preventDefault();
              await addStockRule({
                item_id: ruleItem.trim(),
                target_qty: ruleQty,
                priority: 5,
                is_player_kit: true,
              });
              onRefresh();
            }}
          >
            <input
              value={ruleItem}
              onChange={(e) => setRuleItem(e.target.value)}
              placeholder="minecraft:torch"
              style={{ flex: 1 }}
            />
            <input
              type="number"
              min={1}
              max={4096}
              value={ruleQty}
              onChange={(e) => setRuleQty(parseInt(e.target.value || '64', 10))}
              style={{ width: 90 }}
            />
            <button type="submit" className="primary">Save Rule</button>
          </form>
          <table>
            <thead>
              <tr>
                <th>Item</th>
                <th>Target Qty</th>
                <th>Priority</th>
              </tr>
            </thead>
            <tbody>
              {stockRules.map((r) => (
                <tr key={r.item_id}>
                  <td className="mono">{r.item_id}</td>
                  <td className="num">{r.target_qty}</td>
                  <td className="num">{r.priority}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Zones &amp; Cross-Device Sync</h2>
              <p className="subtext">Protected builds are skipped by mining and explosion recovery paths.</p>
            </div>
            <button
              type="button"
              onClick={async () => {
                const res = await triggerSync();
                setSyncMsg(`Synced: ${res.uploaded.length} up / ${res.downloaded.length} down`);
              }}
            >
              Run Sync
            </button>
          </div>
          {syncMsg && <span className="tag emerald">{syncMsg}</span>}

          <form
            className="row"
            onSubmit={async (e) => {
              e.preventDefault();
              await addZone({
                name: zoneName.trim() || 'Zone',
                kind: zoneKind,
                dimension: 'minecraft:overworld',
                min: { x: -16, y: 60, z: -16 },
                max: { x: 16, y: 80, z: 16 },
              });
              onRefresh();
            }}
          >
            <input
              value={zoneName}
              onChange={(e) => setZoneName(e.target.value)}
              placeholder="Zone Name"
              style={{ flex: 1 }}
            />
            <select value={zoneKind} onChange={(e) => setZoneKind(e.target.value)}>
              <option value="protected">protected</option>
              <option value="base">base</option>
              <option value="work">work</option>
            </select>
            <button type="submit" className="primary">Add Zone</button>
          </form>

          <table>
            <thead>
              <tr>
                <th>Name</th>
                <th>Kind</th>
                <th>Bounds</th>
              </tr>
            </thead>
            <tbody>
              {zones.map((z) => (
                <tr key={z.name}>
                  <td><strong>{z.name}</strong></td>
                  <td><span className={`tag ${z.kind === 'protected' ? 'rose' : 'sky'}`}>{z.kind}</span></td>
                  <td className="mono num">
                    ({z.min.x},{z.min.z})..({z.max.x},{z.max.z})
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};
