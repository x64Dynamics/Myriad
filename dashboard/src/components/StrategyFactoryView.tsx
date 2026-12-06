import React, { useEffect, useState } from 'react';
import { addStockRule, fetchStrategies, RankedStrategy, StockRule } from '../api/client';

interface Props {
  stockRules: StockRule[];
  recipeCount: number;
  onRefresh: () => void;
}

export const StrategyFactoryView: React.FC<Props> = ({ stockRules, recipeCount, onRefresh }) => {
  const [itemQuery, setItemQuery] = useState('minecraft:iron_ingot');
  const [strategies, setStrategies] = useState<RankedStrategy[]>([]);
  const [newStockItem, setNewStockItem] = useState('gt:steel_ingot');
  const [newStockQty, setNewStockQty] = useState(256);

  const loadStrategies = async () => {
    try {
      const list = await fetchStrategies(itemQuery, 256);
      setStrategies(list);
    } catch {
      // ignore offline preview
    }
  };

  useEffect(() => {
    loadStrategies();
  }, []);

  return (
    <div className="main-grid">
      <div className="card">
        <div className="row" style={{ justifyContent: 'space-between' }}>
          <h2>Multi-Strategy Evaluator</h2>
          <span className="pill">{recipeCount} Loaded Recipes</span>
        </div>
        <div className="row">
          <input value={itemQuery} onChange={(e) => setItemQuery(e.target.value)} style={{ flex: 1 }} />
          <button className="primary" onClick={loadStrategies}>Compare Strategies</button>
        </div>
        <table>
          <thead>
            <tr>
              <th>Strategy</th>
              <th>Status</th>
              <th>Est. Time</th>
              <th>Score</th>
            </tr>
          </thead>
          <tbody>
            {strategies.map((r) => (
              <tr key={r.strategy.id}>
                <td><strong>{r.strategy.name}</strong></td>
                <td>
                  <span className={`pill ${r.eligible ? 'online' : ''}`}>
                    {r.eligible ? 'Eligible' : r.ineligible_reason}
                  </span>
                </td>
                <td>{r.estimated_total_minutes.toFixed(1)} min</td>
                <td>{r.overall_score.toFixed(2)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <div className="card">
        <h2>Autopilot Stock Buffers & Player Kit</h2>
        <div className="row">
          <input
            value={newStockItem}
            onChange={(e) => setNewStockItem(e.target.value)}
            placeholder="Item ID (e.g. gt:lv_circuit)"
            style={{ flex: 1 }}
          />
          <input
            type="number"
            value={newStockQty}
            onChange={(e) => setNewStockQty(Number(e.target.value))}
            style={{ width: 90 }}
          />
          <button
            className="primary"
            onClick={async () => {
              await addStockRule({
                item_id: newStockItem,
                target_qty: newStockQty,
                priority: 5,
                is_player_kit: false,
              });
              onRefresh();
            }}
          >
            Set Stock
          </button>
        </div>

        <table>
          <thead>
            <tr>
              <th>Item ID</th>
              <th>Target Buffer</th>
              <th>Type</th>
            </tr>
          </thead>
          <tbody>
            {stockRules.map((r) => (
              <tr key={r.item_id}>
                <td><code>{r.item_id}</code></td>
                <td>{r.target_qty}</td>
                <td><span className="pill">{r.is_player_kit ? 'Player Kit' : 'Factory Buffer'}</span></td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
};
