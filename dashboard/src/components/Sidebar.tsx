import React from 'react';

export type NavViewId =
  | 'overview'
  | 'agents'
  | 'chat'
  | 'vision'
  | 'learning'
  | 'modpack'
  | 'storage'
  | 'settings';

export interface NavItem {
  id: NavViewId;
  label: string;
  badge?: number;
}

interface Props {
  activeView: NavViewId;
  onSelectView: (view: NavViewId) => void;
  wsConnected: boolean;
  items: NavItem[];
  onlineBots: number;
  onlinePlayers: number;
}

export const Sidebar: React.FC<Props> = ({
  activeView,
  onSelectView,
  wsConnected,
  items,
  onlineBots,
  onlinePlayers,
}) => {
  return (
    <aside className="sidebar" aria-label="Primary navigation">
      <div className="brand-row">
        <div className="brand-mark">
          <svg width="26" height="26" viewBox="0 0 24 24" aria-hidden="true">
            <rect
              x="2"
              y="2"
              width="20"
              height="20"
              rx="5"
              fill="rgba(16, 185, 129, 0.14)"
              stroke="#10b981"
              strokeWidth="1.5"
            />
            <path
              d="M6.5 16.5V7.5L12 12.5L17.5 7.5V16.5"
              fill="none"
              stroke="#10b981"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
          <div>
            <strong>Myriad</strong>
            <span>Autonomous Ops</span>
          </div>
        </div>
      </div>

      <nav className="nav-list">
        {items.map((item) => (
          <button
            key={item.id}
            type="button"
            className={`nav-item ${activeView === item.id ? 'active' : ''}`}
            onClick={() => onSelectView(item.id)}
          >
            <span>{item.label}</span>
            {item.badge !== undefined && item.badge > 0 && (
              <span className="nav-badge">{item.badge}</span>
            )}
          </button>
        ))}
      </nav>

      <div className="sidebar-footer">
        <div className={`status-pill ${wsConnected ? 'ok' : ''}`}>
          <span className="status-dot" />
          <span>{wsConnected ? 'Brain Telemetry Live' : 'Polling Mode'}</span>
        </div>
        <div className="row" style={{ justifyContent: 'space-between', padding: '0 4px' }}>
          <span>Squad Online</span>
          <strong className="num">{onlineBots}</strong>
        </div>
        <div className="row" style={{ justifyContent: 'space-between', padding: '0 4px' }}>
          <span>Human Players</span>
          <strong className="num">{onlinePlayers}</strong>
        </div>
      </div>
    </aside>
  );
};
