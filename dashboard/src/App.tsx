import React, { useCallback, useEffect, useState } from 'react';
import { DashboardSnapshot, fetchStatus } from './api/client';
import { AgentsView } from './components/AgentsView';
import { ChatView } from './components/ChatView';
import { LearningView } from './components/LearningView';
import { ModpackView } from './components/ModpackView';
import { OverviewView } from './components/OverviewView';
import { SettingsView } from './components/SettingsView';
import { NavItem, NavViewId, Sidebar } from './components/Sidebar';
import { StorageView } from './components/StorageView';
import { VisionView } from './components/VisionView';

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

const VIEW_META: Record<NavViewId, { title: string; sub: string }> = {
  overview: {
    title: 'Overview',
    sub: 'World trajectory radar, active HTN goals, and safety gates.',
  },
  agents: {
    title: 'Agents',
    sub: 'Deploy workers, inspect vitals, adjust roles, and view read-only inventory.',
  },
  chat: {
    title: 'Command & Chat',
    sub: 'Direct autonomous teammates in natural language and monitor Contract Net bids.',
  },
  vision: {
    title: 'Vision',
    sub: 'Live 3D OpenGL offscreen camera feeds and multi-agent perspective wall.',
  },
  learning: {
    title: 'Learning',
    sub: 'Induced player workflow macros, trail weights, and spatial mistake penalties.',
  },
  modpack: {
    title: 'Modpack',
    sub: 'Multi-step dependency solver, ingested recipes, and production strategy rankings.',
  },
  storage: {
    title: 'Storage & Zones',
    sub: 'Indexed container network, stock targets, protected zones, and sync.',
  },
  settings: {
    title: 'Settings',
    sub: 'AI companion backend configuration and Minecraft world/LAN session hub.',
  },
};

export const App: React.FC = () => {
  const [view, setView] = useState<NavViewId>('overview');
  const [snapshot, setSnapshot] = useState<DashboardSnapshot>(EMPTY_SNAPSHOT);
  const [wsConnected, setWsConnected] = useState(false);
  const [selectedBot, setSelectedBot] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const data = await fetchStatus();
      setSnapshot(data);
    } catch {
      // Offline preview safe
    }
  }, []);

  useEffect(() => {
    void refresh();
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
  const pendingApprovals = (snapshot.pending_approvals ?? []).filter((a) => a.status === 'pending').length;

  const navItems: NavItem[] = [
    { id: 'overview', label: 'Overview', badge: pendingApprovals },
    { id: 'agents', label: 'Agents', badge: activeWorkers.length },
    { id: 'chat', label: 'Command & Chat', badge: snapshot.chat.length },
    { id: 'vision', label: 'Vision' },
    { id: 'learning', label: 'Learning' },
    { id: 'modpack', label: 'Modpack', badge: snapshot.recipe_count },
    { id: 'storage', label: 'Storage & Zones', badge: snapshot.storage.length },
    { id: 'settings', label: 'Settings' },
  ];

  const meta = VIEW_META[view];
  const env = snapshot.world_env ?? { world_time: 1000, is_day: true, raining: false };

  return (
    <div className="app-shell">
      <Sidebar
        activeView={view}
        onSelectView={setView}
        wsConnected={wsConnected}
        items={navItems}
        onlineBots={activeWorkers.length}
        onlinePlayers={onlinePlayers.length}
      />

      <div className="workspace">
        <header className="workspace-header">
          <div>
            <h1>{meta.title}</h1>
            <p className="workspace-sub">{meta.sub}</p>
          </div>
          <div className="row">
            <span className="tag">
              {env.is_day ? 'Daylight' : 'Nighttime'}
              {env.raining ? ' · Raining' : ''}
            </span>
            <span className="tag sky num">{snapshot.recipe_count} Recipes</span>
            <span className="tag emerald num">{activeWorkers.length} Bots Active</span>
          </div>
        </header>

        <main className="main-content">
          {view === 'overview' && (
            <OverviewView
              snapshot={snapshot}
              selectedBot={selectedBot}
              onSelectBot={setSelectedBot}
              onRefresh={refresh}
            />
          )}
          {view === 'agents' && (
            <AgentsView
              bots={snapshot.bots}
              htnPlans={snapshot.htn_plans ?? []}
              selectedBot={selectedBot}
              onSelectBot={setSelectedBot}
              onRefresh={refresh}
            />
          )}
          {view === 'chat' && (
            <ChatView
              chat={snapshot.chat}
              contracts={snapshot.contracts}
              onRefresh={refresh}
            />
          )}
          {view === 'vision' && (
            <VisionView
              bots={snapshot.bots}
              selectedBot={selectedBot}
              onSelectBot={setSelectedBot}
            />
          )}
          {view === 'learning' && <LearningView />}
          {view === 'modpack' && <ModpackView onRefresh={refresh} />}
          {view === 'storage' && (
            <StorageView
              storage={snapshot.storage}
              stockRules={snapshot.stock_rules}
              zones={snapshot.zones}
              onRefresh={refresh}
            />
          )}
          {view === 'settings' && (
            <SettingsView
              bots={snapshot.bots}
              lanWorlds={snapshot.lan_worlds ?? []}
              onRefresh={refresh}
            />
          )}
        </main>
      </div>
    </div>
  );
};

export default App;
