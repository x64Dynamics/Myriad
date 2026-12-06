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
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <h2>Shared Base Storage Index ({storage.length} entries)</h2>
        <div className="row">
          <input
            placeholder="Search items, mods, chests..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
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
              <td><code>{s.item_id}</code></td>
              <td>{s.count}</td>
              <td>{s.label} ({s.container_kind})</td>
              <td>{s.pos.x}, {s.pos.y}, {s.pos.z}</td>
              <td><span className="pill">{s.category}</span></td>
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
    </div>
  );
};
