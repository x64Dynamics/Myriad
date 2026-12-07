import React, { useState } from 'react';
import { sendCommand, StorageEntry } from '../api/client';

interface Props {
  storage: StorageEntry[];
  onAction: () => void;
}

export const StorageExplorer: React.FC<Props> = ({ storage, onAction }) => {
  const [query, setQuery] = useState('');

  const filtered = storage.filter(
    (s) =>
      s.item_id.toLowerCase().includes(query.toLowerCase()) ||
      s.category.toLowerCase().includes(query.toLowerCase()) ||
      s.label.toLowerCase().includes(query.toLowerCase()),
  );

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2>Shared Base Storage Index</h2>
          <p className="subtext">{storage.length} indexed chest &amp; container stacks across base</p>
        </div>
        <div className="row">
          <input
            placeholder="Search items, mods, chests..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            style={{ width: 240 }}
          />
          <button
            className="secondary"
            onClick={async () => {
              await sendCommand('sort all chests at base by category');
              onAction();
            }}
          >
            Sort Base Chests
          </button>
        </div>
      </div>

      {filtered.length === 0 ? (
        <p className="subtext" style={{ padding: '12px 0' }}>
          No matching items indexed yet. Have a courier or FakePlayer inspect nearby chests, or clear your search filter.
        </p>
      ) : (
        <table>
          <thead>
            <tr>
              <th>Item</th>
              <th>Qty</th>
              <th>Container</th>
              <th>Coords</th>
              <th>Category</th>
              <th>Action</th>
            </tr>
          </thead>
          <tbody>
            {filtered.map((s) => (
              <tr key={`${s.container_id}-${s.item_id}`}>
                <td><span className="mono">{s.item_id}</span></td>
                <td className="mono">{s.count}</td>
                <td>{s.label} ({s.container_kind})</td>
                <td className="mono">{s.pos.x}, {s.pos.y}, {s.pos.z}</td>
                <td><span className="tag sky">{s.category}</span></td>
                <td>
                  <button
                    className="secondary"
                    onClick={async () => {
                      await sendCommand(`bring me 32 ${s.item_id.split(':')[1] ?? s.item_id}`);
                      onAction();
                    }}
                  >
                    Fetch 32
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
};
