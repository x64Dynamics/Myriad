import React from 'react';
import { NeuralSnapshotDto } from '../api/client';

export const NeuralPanel: React.FC<{ neural: NeuralSnapshotDto | null }> = ({ neural }) => {
  if (!neural) {
    return null;
  }
  const topProbs = [...(neural.latest_action_probs ?? [])]
    .sort((a, b) => b.probability - a.probability)
    .slice(0, 6);

  return (
    <div className="panel">
      <div className="panel-head">
        <div>
          <h2>Neural Policy &amp; Intent Network (Live Weights)</h2>
          <p className="subtext">
            Policy: {neural.policy_architecture} | Intent: {neural.intent_architecture}
          </p>
        </div>
        <div className="row">
          <span className="tag emerald num">Policy Updates: {neural.policy_updates}</span>
          <span className="tag sky num">Intent Updates: {neural.intent_updates}</span>
          <span className="tag amber num">Reward EMA: {neural.policy_reward_ema.toFixed(2)}</span>
          <span className="tag num">Intent Acc: {(neural.intent_accuracy * 100).toFixed(0)}%</span>
        </div>
      </div>

      <div className="split-even">
        <div>
          <h3 style={{ margin: '0 0 8px', fontSize: '0.88rem' }}>Action Softmax Distribution</h3>
          <div className="stack-col" style={{ gap: 6 }}>
            {topProbs.map((item) => {
              const pct = Math.max(2, Math.min(100, Math.round(item.probability * 100)));
              return (
                <div key={item.action} className="row" style={{ gap: 8, alignItems: 'center' }}>
                  <span className="mono" style={{ minWidth: 165, fontSize: '0.8rem' }}>
                    {item.action}
                  </span>
                  <div
                    style={{
                      flex: 1,
                      height: 8,
                      borderRadius: 4,
                      background: 'rgba(148, 163, 184, 0.16)',
                      overflow: 'hidden',
                    }}
                  >
                    <div
                      style={{
                        width: `${pct}%`,
                        height: '100%',
                        background: '#10b981',
                      }}
                    />
                  </div>
                  <span className="mono num" style={{ minWidth: 42, textAlign: 'right', fontSize: '0.8rem' }}>
                    {(item.probability * 100).toFixed(1)}%
                  </span>
                </div>
              );
            })}
          </div>
        </div>

        <div>
          <h3 style={{ margin: '0 0 8px', fontSize: '0.88rem' }}>Recent Actor-Critic Decisions</h3>
          {(neural.recent_decisions ?? []).length === 0 ? (
            <p className="subtext">No autonomous neural policy transitions logged yet.</p>
          ) : (
            <table>
              <thead>
                <tr>
                  <th>Agent</th>
                  <th>Action</th>
                  <th>Conf</th>
                  <th>Value</th>
                </tr>
              </thead>
              <tbody>
                {neural.recent_decisions.slice(0, 6).map((dec, idx) => (
                  <tr key={`${dec.bot_name}-${dec.timestamp_ms}-${idx}`}>
                    <td><strong>{dec.bot_name}</strong></td>
                    <td className="mono">{dec.action}</td>
                    <td className="num">{(dec.confidence * 100).toFixed(0)}%</td>
                    <td className="num">{dec.value_estimate.toFixed(2)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </div>
    </div>
  );
};
