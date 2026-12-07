import React, { useEffect, useState } from 'react';
import {
  AiConfigView,
  ConnectedBot,
  fetchAiConfig,
  fetchBotState,
  fetchLanWorlds,
  LanWorldEntry,
  sendBotAction,
  testAiConnection,
  UniversalBotState,
  updateAiConfig,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  lanWorlds: LanWorldEntry[];
  onRefresh: () => void;
}

export const SettingsView: React.FC<Props> = ({ bots, lanWorlds, onRefresh }) => {
  const [aiCfg, setAiCfg] = useState<AiConfigView | null>(null);
  const [backend, setBackend] = useState('local_procedural');
  const [baseUrl, setBaseUrl] = useState('http://127.0.0.1:11434');
  const [model, setModel] = useState('qwen2.5:3b');
  const [apiKey, setApiKey] = useState('');
  const [autonomy, setAutonomy] = useState(true);
  const [chatterMode, setChatterMode] = useState('natural');
  const [aiStatus, setAiStatus] = useState('');

  const hostClient =
    bots.find((b) => b.body_kind === 'HumanClient' || b.body_kind === 'HeadlessModdedClient') ??
    bots[0];
  const [sessionState, setSessionState] = useState<UniversalBotState | null>(null);
  const [serverAddr, setServerAddr] = useState('127.0.0.1:25565');
  const [worldName, setWorldName] = useState('Myriad World');
  const [worldMode, setWorldMode] = useState('survival');
  const [discoveredLan, setDiscoveredLan] = useState<LanWorldEntry[]>(lanWorlds);
  const [sessionMsg, setSessionMsg] = useState('');

  useEffect(() => {
    setDiscoveredLan(lanWorlds);
  }, [lanWorlds]);

  useEffect(() => {
    void fetchAiConfig()
      .then((c) => {
        setAiCfg(c);
        setBackend(c.backend);
        setBaseUrl(c.base_url);
        setModel(c.model);
        setAutonomy(c.autonomy_enabled);
        setChatterMode(c.chatter_mode);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!hostClient?.bot_name) return;
    void fetchBotState(hostClient.bot_name)
      .then(setSessionState)
      .catch(() => {});
  }, [hostClient?.bot_name]);

  const runSessionAction = async (kind: string, payload: Record<string, unknown> = {}) => {
    if (!hostClient?.bot_name) {
      setSessionMsg('No active Minecraft client connected.');
      return;
    }
    const res = await sendBotAction(hostClient.bot_name, kind, payload, 4000);
    setSessionMsg(`${kind}: ${JSON.stringify(res).slice(0, 140)}`);
    const st = await fetchBotState(hostClient.bot_name).catch(() => null);
    if (st) setSessionState(st);
    const lan = await fetchLanWorlds().catch(() => []);
    if (lan.length > 0) setDiscoveredLan(lan);
    onRefresh();
  };

  return (
    <div className="split-even">
      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>AI Companion Provider &amp; Autonomy</h2>
            <p className="subtext">Configure local Ollama, OpenAI-compatible endpoints, or built-in procedural reasoning.</p>
          </div>
          {aiStatus && <span className="tag emerald">{aiStatus}</span>}
        </div>

        <div className="stack-col">
          <div className="row">
            <label style={{ minWidth: 110 }} htmlFor="ai-backend">Provider</label>
            <select
              id="ai-backend"
              value={backend}
              onChange={(e) => setBackend(e.target.value)}
              style={{ flex: 1 }}
            >
              <option value="local_procedural">local_procedural (Built-In)</option>
              <option value="ollama">ollama</option>
              <option value="openai_compat">openai_compat</option>
            </select>
          </div>

          <div className="row">
            <label style={{ minWidth: 110 }} htmlFor="ai-base-url">Base URL</label>
            <input
              id="ai-base-url"
              value={baseUrl}
              onChange={(e) => setBaseUrl(e.target.value)}
              style={{ flex: 1 }}
            />
          </div>

          <div className="row">
            <label style={{ minWidth: 110 }} htmlFor="ai-model">Model</label>
            <input
              id="ai-model"
              value={model}
              onChange={(e) => setModel(e.target.value)}
              style={{ flex: 1 }}
            />
          </div>

          <div className="row">
            <label style={{ minWidth: 110 }} htmlFor="ai-key">API Key</label>
            <input
              id="ai-key"
              type="password"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
              placeholder={aiCfg?.api_key_configured ? 'Configured (leave blank to keep)' : 'Optional key'}
              style={{ flex: 1 }}
            />
          </div>

          <div className="row">
            <label style={{ minWidth: 110 }} htmlFor="ai-chatter">Chatter</label>
            <select
              id="ai-chatter"
              value={chatterMode}
              onChange={(e) => setChatterMode(e.target.value)}
              style={{ flex: 1 }}
            >
              <option value="natural">natural</option>
              <option value="lively">lively</option>
              <option value="quiet">quiet</option>
              <option value="off">off</option>
            </select>
            <label className="row" style={{ cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={autonomy}
                onChange={(e) => setAutonomy(e.target.checked)}
              />
              <span>Idle Autonomy</span>
            </label>
          </div>

          <div className="row">
            <button
              type="button"
              className="primary"
              onClick={async () => {
                const updated = await updateAiConfig({
                  backend,
                  base_url: baseUrl,
                  model,
                  api_key: apiKey || undefined,
                  autonomy_enabled: autonomy,
                  chatter_mode: chatterMode,
                });
                setAiCfg(updated);
                setAiStatus(`Saved (${updated.backend})`);
                onRefresh();
              }}
            >
              Save AI Settings
            </button>
            <button
              type="button"
              onClick={async () => {
                const res = await testAiConnection();
                setAiStatus(`${res.speaking_bot} (${res.latency_ms}ms): ${res.sample_reply.slice(0, 60)}`);
              }}
            >
              Test AI Connection
            </button>
          </div>
        </div>
      </div>

      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>World &amp; LAN Session Management</h2>
            <p className="subtext">Connect the host client to multiplayer servers or host local singleplayer/LAN worlds.</p>
          </div>
          {sessionMsg && <span className="tag sky">{sessionMsg}</span>}
        </div>

        <div className="row">
          <span className="tag sky">Host: {hostClient?.bot_name ?? 'None'}</span>
          <span className="tag emerald">
            In World: {String(sessionState?.session?.in_world ?? false)}
          </span>
        </div>

        <div className="row">
          <input
            value={serverAddr}
            onChange={(e) => setServerAddr(e.target.value)}
            placeholder="127.0.0.1:25565"
            style={{ flex: 1 }}
          />
          <button
            type="button"
            className="primary"
            onClick={() => void runSessionAction('session.connect_server', { address: serverAddr })}
          >
            Join Server
          </button>
          <button
            type="button"
            onClick={() => void runSessionAction('session.scan_lan')}
          >
            Scan LAN
          </button>
        </div>

        <div className="row">
          <input
            value={worldName}
            onChange={(e) => setWorldName(e.target.value)}
            placeholder="Singleplayer World Name"
            style={{ flex: 1 }}
          />
          <select value={worldMode} onChange={(e) => setWorldMode(e.target.value)}>
            <option value="survival">survival</option>
            <option value="creative">creative</option>
          </select>
          <button
            type="button"
            onClick={() =>
              void runSessionAction('session.create_world', {
                name: worldName,
                gameMode: worldMode,
                allowCommands: true,
              })
            }
          >
            Launch Singleplayer
          </button>
          <button
            type="button"
            onClick={() =>
              void runSessionAction('session.open_to_lan', {
                port: 0,
                gameMode: worldMode,
                allowCommands: true,
              })
            }
          >
            Open LAN
          </button>
        </div>

        {discoveredLan.length > 0 && (
          <table>
            <thead>
              <tr>
                <th>Discovered LAN</th>
                <th>Address</th>
                <th>Join</th>
              </tr>
            </thead>
            <tbody>
              {discoveredLan.map((lw) => (
                <tr key={lw.address}>
                  <td>{lw.motd}</td>
                  <td className="mono">{lw.address}</td>
                  <td>
                    <button
                      type="button"
                      onClick={() =>
                        void runSessionAction('session.connect_server', {
                          address: lw.address,
                          name: lw.motd,
                          lan: true,
                        })
                      }
                    >
                      Connect
                    </button>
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
