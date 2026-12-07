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
  const [newStockItem, setNewStockItem] = useState('minecraft:iron_ingot');
  const [newStockQty, setNewStockQty] = useState(64);

  const loadStrategies = async () => {
    try {
      const list = await fetchStrategies(itemQuery, 256);
      setStrategies(Array.isArray(list) ? list : []);
    } catch {
      setStrategies([]);
    }
  };

  useEffect(() => {
    void loadStrategies();
  }, []);

  return (
    <div className="split-even">
      <div className="card">
        <div className="card-header">
          <div>
            <h2>Multi-Strategy Evaluator</h2>
            <p className="subtext">Ranks gathering, smelting, and machine processing routes.</p>
          </div>
          <span className="tag sky mono">{recipeCount} Recipes</span>
        </div>
        <div className="row">
          <input value={itemQuery} onChange={(e) => setItemQuery(e.target.value)} style={{ flex: 1 }} />
          <button className="primary" onClick={() => void loadStrategies()}>
            Compare Strategies
          </button>
        </div>
        {strategies.length === 0 ? (
          <p className="subtext">No strategies evaluated yet for this item.</p>
        ) : (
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
                    <span className={`tag ${r.eligible ? 'emerald' : 'amber'}`}>
                      {r.eligible ? 'Eligible' : r.ineligible_reason}
                    </span>
                  </td>
                  <td className="mono">{r.estimated_total_minutes.toFixed(1)} min</td>
                  <td className="mono">{r.overall_score.toFixed(2)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2>Autopilot Stock Buffers &amp; Player Kit</h2>
            <p className="subtext">Background thresholds maintained autonomously by free squad members.</p>
          </div>
        </div>
        <div className="row">
          <input
            value={newStockItem}
            onChange={(e) => setNewStockItem(e.target.value)}
            placeholder="Item ID (e.g. minecraft:oak_log)"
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

        {stockRules.length === 0 ? (
          <p className="subtext">No background stock buffers configured.</p>
        ) : (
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
                  <td><span className="mono">{r.item_id}</span></td>
                  <td className="mono">{r.target_qty}</td>
                  <td>
                    <span className={`tag ${r.is_player_kit ? 'sky' : ''}`}>
                      {r.is_player_kit ? 'Player Kit' : 'Factory Buffer'}
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
};
