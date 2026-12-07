import React, { useCallback, useEffect, useState } from 'react';
import { DashboardSnapshot, fetchStatus, sendCommand } from './api/client';
import { BidChatConsole } from './components/BidChatConsole';
import { BotSettingsDeck } from './components/BotSettingsDeck';
import { BotSquadPanel } from './components/BotSquadPanel';
import { LiveMap2D } from './components/LiveMap2D';
import { LiveStreamStudio } from './components/LiveStreamStudio';
import { StorageExplorer } from './components/StorageExplorer';
import { StrategyFactoryView } from './components/StrategyFactoryView';
import { WorldServerLanHub } from './components/WorldServerLanHub';
import { ZoneAndSyncPanel } from './components/ZoneAndSyncPanel';

type Tab = 'overview' | 'streams' | 'worlds' | 'settings' | 'storage' | 'strategies' | 'zones';

const EMPTY_SNAPSHOT: DashboardSnapshot = {
  bots: [],
  players: [],
  world_env: { world_time: 1000, is_day: true, raining: false },
  contracts: [],
  chat: [],
  zones: [],
  storage: [],
  stock_rules: [],
  recipe_count: 0,
  loaded_sections: 0,
  autonomy_profile: 'personal_proactive',
  lan_worlds: [],
  htn_plans: [],
  pending_approvals: [],
};

export const App: React.FC = () => {
  const [tab, setTab] = useState<Tab>('overview');
  const [snapshot, setSnapshot] = useState<DashboardSnapshot>(EMPTY_SNAPSHOT);
  const [wsConnected, setWsConnected] = useState(false);
  const [selectedKvmBot, setSelectedKvmBot] = useState<string | null>(null);
  const [quickCmd, setQuickCmd] = useState('');

  const refresh = useCallback(async () => {
    try {
      const data = await fetchStatus();
      setSnapshot(data);
    } catch {
      // Offline preview safe
    }
  }, []);

  useEffect(() => {
    refresh();
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    let ws: WebSocket | null = null;
    try {
      ws = new WebSocket(`${proto}//${window.location.host}/ws`);
      ws.onopen = () => setWsConnected(true);
      ws.onclose = () => setWsConnected(false);
      ws.onmessage = (ev) => {
        try {
          setSnapshot(JSON.parse(ev.data));
        } catch {
          // ignore
        }
      };
    } catch {
      // ignore in jsdom
    }
    return () => ws?.close();
  }, [refresh]);

  const activeWorkers = snapshot.bots.filter(
    (b) => b.body_kind !== 'HumanClient' && b.body_kind !== 'ServerPlugin',
  );
  const onlinePlayers = snapshot.players ?? [];
  const env = snapshot.world_env ?? { world_time: 1000, is_day: true, raining: false };
  const pendingApprovals = (snapshot.pending_approvals ?? []).filter((a) => a.status === 'pending').length;

  const submitQuick = async (e: React.FormEvent) => {
    e.preventDefault();
    const txt = quickCmd.trim();
    if (!txt) return;
    setQuickCmd('');
    await sendCommand(txt);
    refresh();
  };

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="topbar-row">
          <div className="brand-block">
            <div className="brand-badge">
              <svg width="24" height="24" viewBox="0 0 24 24" aria-hidden="true">
                <defs>
                  <linearGradient id="myrLogo" x1="0" y1="0" x2="1" y2="1">
                    <stop offset="0%" stopColor="#38bdf8" />
                    <stop offset="100%" stopColor="#10b981" />
                  </linearGradient>
                </defs>
                <rect x="2" y="2" width="20" height="20" rx="5" fill="url(#myrLogo)" fillOpacity="0.18" stroke="url(#myrLogo)" strokeWidth="1.5" />
                <path d="M6 17V7l6 5 6-5v10" fill="none" stroke="url(#myrLogo)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
              </svg>
              <span className="brand-title">MYRIAD</span>
            </div>

            <div className="metrics-strip">
              <span className="metric-item">
                <span className={`live-pulse ${wsConnected ? '' : 'amber'}`} />
                <span className={`metric-value ${wsConnected ? 'online' : 'amber'}`}>
                  {wsConnected ? 'Live' : 'Polling'}
                </span>
              </span>
              <span className="metric-item">
                Agents <span className="metric-value sky">{activeWorkers.length}</span>
              </span>
              <span className="metric-item">
                Players <span className="metric-value">{onlinePlayers.length}</span>
              </span>
              <span className="metric-item">
                {env.is_day ? '☀ Day' : '☾ Night'}
                {env.raining ? ' · ☂ Rain' : ''}
              </span>
              <span className="metric-item">
                Chunks <span className="metric-value">{snapshot.loaded_sections}</span>
              </span>
              {snapshot.ai_config && (
                <button
                  type="button"
                  className="metric-item clickable"
                  onClick={() => setTab('settings')}
                  title="Configure AI model or Ollama / OpenAI endpoint"
                >
                  AI <span className="metric-value sky">{snapshot.ai_config.backend}</span>
                </button>
              )}
              {pendingApprovals > 0 && (
                <button
                  type="button"
                  className="metric-item clickable"
                  style={{ borderColor: 'rgba(245, 158, 11, 0.5)' }}
                  onClick={() => setTab('overview')}
                >
                  <span className="metric-value amber">{pendingApprovals} Approval{pendingApprovals > 1 ? 's' : ''}</span>
                </button>
              )}
            </div>
          </div>

          <form className="quick-bar" onSubmit={submitQuick}>
            <input
              style={{ flex: 1 }}
              placeholder="Talk or command squad (e.g. 'kyro chop 4 oak logs then craft planks')..."
              value={quickCmd}
              onChange={(e) => setQuickCmd(e.target.value)}
            />
            <button type="submit" className="primary">
              Send
            </button>
          </form>
        </div>

        <nav className="nav-tabs">
          <button className={`tab-btn ${tab === 'overview' ? 'active' : ''}`} onClick={() => setTab('overview')}>
            Command Center
          </button>
          <button className={`tab-btn ${tab === 'streams' ? 'active' : ''}`} onClick={() => setTab('streams')}>
            Cameras &amp; KVM
          </button>
          <button className={`tab-btn ${tab === 'worlds' ? 'active' : ''}`} onClick={() => setTab('worlds')}>
            Worlds &amp; Servers
          </button>
          <button className={`tab-btn ${tab === 'settings' ? 'active' : ''}`} onClick={() => setTab('settings')}>
            AI &amp; Settings
          </button>
          <button className={`tab-btn ${tab === 'storage' ? 'active' : ''}`} onClick={() => setTab('storage')}>
            Base Storage
          </button>
          <button className={`tab-btn ${tab === 'strategies' ? 'active' : ''}`} onClick={() => setTab('strategies')}>
            Strategies &amp; Stock
          </button>
          <button className={`tab-btn ${tab === 'zones' ? 'active' : ''}`} onClick={() => setTab('zones')}>
            Zones &amp; Sync
          </button>
        </nav>
      </header>

      <div className="page-wrap">
        {tab === 'overview' && (
          <main className="main-grid">
            <div className="stack-col">
              <LiveMap2D
                bots={snapshot.bots}
                players={onlinePlayers}
                zones={snapshot.zones}
                storage={snapshot.storage}
                selectedBot={selectedKvmBot}
                onSelectBot={setSelectedKvmBot}
                onRefresh={refresh}
              />
              <BidChatConsole
                chat={snapshot.chat}
                htnPlans={snapshot.htn_plans ?? []}
                pendingApprovals={snapshot.pending_approvals ?? []}
                onCommandSent={refresh}
              />
            </div>
            <BotSquadPanel
              bots={snapshot.bots}
              selectedBot={selectedKvmBot}
              onSelectBot={setSelectedKvmBot}
              onRefresh={refresh}
              onOpenKvm={(botName) => {
                setSelectedKvmBot(botName);
                setTab('streams');
              }}
            />
          </main>
        )}

        {tab === 'streams' && (
          <LiveStreamStudio
            bots={snapshot.bots}
            selectedBot={selectedKvmBot}
            onSelectBot={setSelectedKvmBot}
            onRefresh={refresh}
          />
        )}

        {tab === 'worlds' && (
          <WorldServerLanHub
            bots={snapshot.bots}
            lanWorlds={snapshot.lan_worlds ?? []}
            selectedBot={selectedKvmBot}
            onSelectBot={setSelectedKvmBot}
            onRefresh={refresh}
          />
        )}

        {tab === 'settings' && (
          <BotSettingsDeck
            bots={snapshot.bots}
            aiConfig={snapshot.ai_config}
            selectedBot={selectedKvmBot}
            onSelectBot={setSelectedKvmBot}
            onRefresh={refresh}
          />
        )}

        {tab === 'storage' && <StorageExplorer storage={snapshot.storage} onAction={refresh} />}

        {tab === 'strategies' && (
          <StrategyFactoryView
            stockRules={snapshot.stock_rules}
            recipeCount={snapshot.recipe_count}
            onRefresh={refresh}
          />
        )}

        {tab === 'zones' && <ZoneAndSyncPanel zones={snapshot.zones} onRefresh={refresh} />}
      </div>
    </div>
  );
};

export default App;
