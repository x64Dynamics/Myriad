import React, { useEffect, useState } from 'react';
import {
  CraftPlanDto,
  fetchModpack,
  fetchModpackPlan,
  fetchStrategies,
  ModpackOverviewDto,
  RankedStrategy,
  sendCommand,
} from '../api/client';

export const ModpackView: React.FC<{ onRefresh: () => void }> = ({ onRefresh }) => {
  const [overview, setOverview] = useState<ModpackOverviewDto | null>(null);
  const [search, setSearch] = useState('');
  const [goalItem, setGoalItem] = useState('minecraft:wooden_pickaxe');
  const [goalQty, setGoalQty] = useState(1);
  const [craftPlan, setCraftPlan] = useState<CraftPlanDto | null>(null);
  const [strategies, setStrategies] = useState<RankedStrategy[]>([]);
  const [assignStatus, setAssignStatus] = useState('');

  const loadOverview = async (q = '') => {
    try {
      const ov = await fetchModpack(q);
      setOverview(ov);
    } catch {
      // Offline safe
    }
  };

  const solveGoal = async (item = goalItem, qty = goalQty) => {
    try {
      const [plan, strats] = await Promise.all([
        fetchModpackPlan(item, qty),
        fetchStrategies(item, Math.max(16, qty)).catch(() => []),
      ]);
      setCraftPlan(plan);
      setStrategies(Array.isArray(strats) ? strats : []);
    } catch {
      // Offline safe
    }
  };

  useEffect(() => {
    void loadOverview('');
    void solveGoal('minecraft:wooden_pickaxe', 1);
  }, []);

  return (
    <div className="stack-col">
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">Ingested Recipes</div>
          <div className="kpi-value">{overview?.recipe_count ?? 0}</div>
          <div className="kpi-meta">Persisted in SQLite RecipeGraph</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Registry Catalog</div>
          <div className="kpi-value">{overview?.catalog_count ?? 0}</div>
          <div className="kpi-meta">Items mapped for NLU discovery</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Mod Namespaces</div>
          <div className="kpi-value">{overview?.mods.length ?? 0}</div>
          <div className="kpi-meta">Active recipe namespaces</div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Machine Types</div>
          <div className="kpi-value">{overview?.machines.length ?? 0}</div>
          <div className="kpi-meta">{overview?.quests_count ?? 0} quest entries</div>
        </div>
      </div>

      <div className="split-main">
        <div className="panel">
          <div className="panel-head">
            <div>
              <h2>Dependency Tree &amp; Recipe Planner</h2>
              <p className="subtext">Resolve intermediate steps, raw materials, catalysts, and tick/FE budgets.</p>
            </div>
            {assignStatus && <span className="tag emerald">{assignStatus}</span>}
          </div>

          <form
            className="row"
            onSubmit={(e) => {
              e.preventDefault();
              void solveGoal(goalItem, goalQty);
            }}
          >
            <input
              value={goalItem}
              onChange={(e) => setGoalItem(e.target.value)}
              placeholder="minecraft:wooden_pickaxe or gt:lv_circuit"
              aria-label="Target item ID"
              style={{ flex: 1 }}
            />
            <input
              type="number"
              min={1}
              max={512}
              value={goalQty}
              onChange={(e) => setGoalQty(Math.max(1, parseInt(e.target.value || '1', 10)))}
              aria-label="Quantity"
              style={{ width: 90 }}
            />
            <button type="submit" className="primary">
              Solve Recipe Chain
            </button>
            <button
              type="button"
              onClick={async () => {
                const cmd = `craft ${goalQty} ${goalItem}`;
                await sendCommand(cmd);
                setAssignStatus(`Assigned "${cmd}" to squad`);
                onRefresh();
              }}
            >
              Assign to Squad
            </button>
          </form>

          {craftPlan && (
            <div className="stack-col">
              <div className="row">
                <span className="tag emerald num">Steps: {craftPlan.steps.length}</span>
                <span className="tag sky num">Time: {(craftPlan.total_ticks / 20).toFixed(1)}s</span>
                <span className="tag num">Energy: {craftPlan.total_energy} FE</span>
                {Object.entries(craftPlan.raw_materials_needed).map(([raw, q]) => (
                  <span key={raw} className="tag amber mono num">
                    Raw {q}x {raw.replace('minecraft:', '')}
                  </span>
                ))}
              </div>

              {craftPlan.steps.length === 0 ? (
                <p className="subtext">No multi-step recipe path found or inputs already satisfied by stock.</p>
              ) : (
                <table>
                  <thead>
                    <tr>
                      <th>Step</th>
                      <th>Output</th>
                      <th>Machine</th>
                      <th>Inputs Consumed</th>
                    </tr>
                  </thead>
                  <tbody>
                    {craftPlan.steps.map((st, idx) => (
                      <tr key={`${st.recipe_id}-${idx}`}>
                        <td className="num">{idx + 1}</td>
                        <td className="mono num">
                          {st.produced_qty}x {st.output_item}
                        </td>
                        <td>
                          <span className="tag sky">{st.machine_type}</span>
                        </td>
                        <td className="mono">
                          {st.inputs_consumed.map(([id, q]) => `${q}x ${id.replace('minecraft:', '')}`).join(', ')}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          )}
        </div>

        <div className="stack-col">
          <div className="panel">
            <div className="panel-head">
              <div>
                <h2>Production Strategy Rankings</h2>
                <p className="subtext">Vanilla vs modded automated lines ranked by yield and feasibility.</p>
              </div>
            </div>
            {strategies.length === 0 ? (
              <p className="subtext">Select an item to rank automated production routes.</p>
            ) : (
              <table>
                <thead>
                  <tr>
                    <th>Strategy</th>
                    <th>Score</th>
                    <th>Status</th>
                  </tr>
                </thead>
                <tbody>
                  {strategies.slice(0, 6).map((s) => (
                    <tr key={s.strategy.id}>
                      <td>
                        <strong>{s.strategy.name}</strong>
                      </td>
                      <td className="num">{s.overall_score.toFixed(2)}</td>
                      <td>
                        <span className={`tag ${s.eligible ? 'emerald' : ''}`}>
                          {s.eligible ? 'Ready' : s.ineligible_reason ?? 'Locked'}
                        </span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          <div className="panel">
            <div className="panel-head">
              <h2>Namespaces &amp; Machines</h2>
            </div>
            <div className="row">
              {(overview?.mods ?? []).map((m) => (
                <span key={m.mod_id} className="tag emerald mono num">
                  {m.mod_id}: {m.count}
                </span>
              ))}
              {(overview?.machines ?? []).map((mc) => (
                <span key={mc.machine} className="tag mono num">
                  {mc.machine}: {mc.count}
                </span>
              ))}
            </div>
          </div>
        </div>
      </div>

      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Searchable Recipe Catalog</h2>
            <p className="subtext">Browse ingested recipes synced live from the connected server.</p>
          </div>
          <form
            className="row"
            onSubmit={(e) => {
              e.preventDefault();
              void loadOverview(search);
            }}
          >
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search recipe, mod, or item..."
              style={{ width: 240 }}
            />
            <button type="submit">Filter</button>
          </form>
        </div>

        <table>
          <thead>
            <tr>
              <th>Recipe ID</th>
              <th>Machine</th>
              <th>Outputs</th>
              <th>Inputs</th>
            </tr>
          </thead>
          <tbody>
            {(overview?.sample_recipes ?? []).slice(0, 20).map((r) => (
              <tr key={r.recipe_id}>
                <td className="mono">{r.recipe_id}</td>
                <td><span className="tag sky">{r.machine_type}</span></td>
                <td className="mono num">
                  {r.outputs.map(([id, q]) => `${q}x ${id.replace('minecraft:', '')}`).join(', ')}
                </td>
                <td className="mono num">
                  {r.inputs.map(([id, q]) => `${q}x ${id.replace('minecraft:', '')}`).join(', ')}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
};
