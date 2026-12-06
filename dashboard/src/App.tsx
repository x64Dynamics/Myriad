import React, { useCallback, useEffect, useState } from 'react';
import { DashboardSnapshot, fetchStatus } from './api/client';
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

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <span>MYRIAD</span>
          <span className={`pill ${wsConnected ? 'online' : ''}`}>
            {wsConnected ? 'Brain WS Live' : 'Standalone / Polling'}
          </span>
          <span className="pill accent">Profile: {snapshot.autonomy_profile}</span>
          <span className="pill">{snapshot.loaded_sections} Sections Cached</span>
        </div>

        <nav className="nav-tabs">
          <button className={`tab-btn ${tab === 'overview' ? 'active' : ''}`} onClick={() => setTab('overview')}>
            Overview &amp; Squad
          </button>
          <button className={`tab-btn ${tab === 'streams' ? 'active' : ''}`} onClick={() => setTab('streams')}>
            Live Streams &amp; KVM
          </button>
          <button className={`tab-btn ${tab === 'worlds' ? 'active' : ''}`} onClick={() => setTab('worlds')}>
            Worlds, Servers &amp; LAN
          </button>
          <button className={`tab-btn ${tab === 'settings' ? 'active' : ''}`} onClick={() => setTab('settings')}>
            Settings &amp; Headless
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

      {tab === 'overview' && (
        <main className="main-grid">
          <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <LiveMap2D bots={snapshot.bots} zones={snapshot.zones} storage={snapshot.storage} />
            <BidChatConsole
              chat={snapshot.chat}
              htnPlans={snapshot.htn_plans ?? []}
              pendingApprovals={snapshot.pending_approvals ?? []}
              onCommandSent={refresh}
            />
          </div>
          <BotSquadPanel
            bots={snapshot.bots}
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
          selectedBot={selectedKvmBot}
          onSelectBot={setSelectedKvmBot}
        />
      )}

      {tab === 'storage' && (
        <main style={{ padding: 16 }}>
          <StorageExplorer storage={snapshot.storage} onAction={refresh} />
        </main>
      )}

      {tab === 'strategies' && (
        <StrategyFactoryView
          stockRules={snapshot.stock_rules}
          recipeCount={snapshot.recipe_count}
          onRefresh={refresh}
        />
      )}

      {tab === 'zones' && <ZoneAndSyncPanel zones={snapshot.zones} onRefresh={refresh} />}
    </div>
  );
};

export default App;
