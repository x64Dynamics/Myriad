import React, { useState } from 'react';
import { ChatFeedEntry, sendCommand } from '../api/client';

interface Props {
  chat: ChatFeedEntry[];
  contracts: { id: string; title: string; status: string; assigned_bot: string | null }[];
  onRefresh: () => void;
}

const PROMPT_PRESETS = [
  'Kyro fly to 60 80 60',
  'Gather 8 oak logs and planks',
  'Sort base storage chests',
  'Craft wooden pickaxe',
  'Status report',
];

export const ChatView: React.FC<Props> = ({ chat, contracts, onRefresh }) => {
  const [filter, setFilter] = useState<'all' | 'bot' | 'negotiation' | 'alert'>('all');
  const [input, setInput] = useState('');
  const [busy, setBusy] = useState(false);

  const visibleChat = chat
    .filter((entry) => filter === 'all' || entry.kind === filter)
    .slice(-80);

  const dispatchPrompt = async (text: string) => {
    const clean = text.trim();
    if (!clean) return;
    setBusy(true);
    try {
      await sendCommand(clean);
      onRefresh();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="split-main">
      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Natural-Language Command &amp; Community Feed</h2>
            <p className="subtext">Direct autonomous bots in plain English; Contract Net bids resolve automatically.</p>
          </div>
          <div className="row">
            {(['all', 'bot', 'negotiation', 'alert'] as const).map((k) => (
              <button
                key={k}
                type="button"
                className={filter === k ? 'primary' : ''}
                onClick={() => setFilter(k)}
              >
                {k === 'all' ? 'All' : k === 'bot' ? 'Squad' : k === 'negotiation' ? 'CNP Bids' : 'Alerts'}
              </button>
            ))}
          </div>
        </div>

        <div className="chat-feed">
          {visibleChat.length === 0 ? (
            <p className="subtext">No conversation entries matching this filter yet.</p>
          ) : (
            visibleChat.map((entry) => (
              <div key={entry.id} className="chat-row">
                <div className="row" style={{ justifyContent: 'space-between', marginBottom: 4 }}>
                  <strong style={{ color: entry.kind === 'player' ? 'var(--sky)' : 'var(--emerald)' }}>
                    {entry.sender}
                  </strong>
                  <span className="tag">{entry.kind}</span>
                </div>
                <div>{entry.text}</div>
              </div>
            ))
          )}
        </div>

        <form
          className="row"
          onSubmit={async (e) => {
            e.preventDefault();
            const txt = input;
            setInput('');
            await dispatchPrompt(txt);
          }}
        >
          <input
            value={input}
            onChange={(e) => setInput(e.target.value)}
            placeholder="Command bots (e.g. Kyro fly to 80 75 -80, chop 6 oak logs, or follow me)"
            style={{ flex: 1 }}
            disabled={busy}
          />
          <button type="submit" className="primary" disabled={busy || !input.trim()}>
            Send Directive
          </button>
        </form>

        <div className="row">
          {PROMPT_PRESETS.map((preset) => (
            <button
              key={preset}
              type="button"
              onClick={() => void dispatchPrompt(preset)}
              disabled={busy}
            >
              {preset}
            </button>
          ))}
        </div>
      </div>

      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Contract Net Auctions</h2>
            <p className="subtext">Recent task allocations won by capability + distance scoring.</p>
          </div>
          <span className="tag sky num">{contracts.length} total</span>
        </div>
        {contracts.length === 0 ? (
          <p className="subtext">No contracts dispatched yet.</p>
        ) : (
          <table>
            <thead>
              <tr>
                <th>Task</th>
                <th>Winner</th>
                <th>Status</th>
              </tr>
            </thead>
            <tbody>
              {contracts.slice(-15).reverse().map((c) => (
                <tr key={c.id}>
                  <td>{c.title}</td>
                  <td className="mono">{c.assigned_bot ?? 'Unassigned'}</td>
                  <td>
                    <span
                      className={`tag ${
                        c.status === 'Completed'
                          ? 'emerald'
                          : c.status === 'Assigned'
                          ? 'sky'
                          : 'amber'
                      }`}
                    >
                      {c.status}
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
