import React, { useEffect, useState } from 'react';
import {
  ConnectedBot,
  disconnectBot,
  fetchBotState,
  fetchLanWorlds,
  LanWorldEntry,
  sendBotAction,
  spawnProtocolBot,
  UniversalBotState,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  lanWorlds: LanWorldEntry[];
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
  onRefresh: () => void;
}

export const WorldServerLanHub: React.FC<Props> = ({
  bots,
  lanWorlds,
  selectedBot,
  onSelectBot,
  onRefresh,
}) => {
  const clientBot =
    bots.find((b) => b.bot_name === selectedBot) ??
    bots.find((b) => b.body_kind === 'HeadlessModdedClient') ??
    bots[0];
  const hostName = clientBot?.bot_name ?? '';

  const [state, setState] = useState<UniversalBotState | null>(null);
  const [discoveredLan, setDiscoveredLan] = useState<LanWorldEntry[]>(lanWorlds);
  const [worldName, setWorldName] = useState('Myriad World');
  const [worldSeed, setWorldSeed] = useState('');
  const [worldMode, setWorldMode] = useState('survival');
  const [lanPort, setLanPort] = useState('');
  const [serverAddr, setServerAddr] = useState('127.0.0.1:25565');
  const [fakeName, setFakeName] = useState('Kyro');
  const [fakeRole, setFakeRole] = useState('miner');
  const [protoName, setProtoName] = useState('ScoutProto');
  const [protoAddr, setProtoAddr] = useState('127.0.0.1:25565');
  const [statusLog, setStatusLog] = useState('Ready for singleplayer, Open-to-LAN, server join, or FakePlayer/Protocol spawn');

  useEffect(() => {
    setDiscoveredLan(lanWorlds);
  }, [lanWorlds]);

  const reloadSession = async () => {
    if (hostName) {
      try {
        const st = await fetchBotState(hostName);
        setState(st);
      } catch {
        // ignore
      }
    }
    const lan = await fetchLanWorlds();
    if (lan.length > 0) {
      setDiscoveredLan(lan);
      if (!protoAddr || protoAddr === '127.0.0.1:25565') {
        setProtoAddr(lan[0].address);
      }
    }
  };

  useEffect(() => {
    void reloadSession();
  }, [hostName]);

  const act = async (kind: string, payload: Record<string, unknown> = {}) => {
    if (!hostName) {
      setStatusLog('No client bot connected to execute client session actions.');
      return;
    }
    setStatusLog(`Executing ${kind}...`);
    const res = await sendBotAction(hostName, kind, payload, 4000);
    setStatusLog(`${kind} -> ${JSON.stringify(res).slice(0, 180)}`);
    await reloadSession();
    onRefresh();
  };

  const worlds = state?.worlds?.worlds ?? [];
  const sess = state?.session ?? {};

  return (
    <main className="main-grid">
      <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
        {/* Singleplayer Worlds & Launch */}
        <div className="card">
          <div className="row" style={{ justifyContent: 'space-between' }}>
            <h2>Singleplayer Worlds &amp; Host Client</h2>
            <div className="row">
              <select
                value={hostName}
                onChange={(e) => onSelectBot(e.target.value)}
              >
                {bots.length === 0 && <option value="">No Host Bot Connected</option>}
                {bots.map((b) => (
                  <option key={b.bot_id} value={b.bot_name}>
                    {b.bot_name} ({b.body_kind})
                  </option>
                ))}
              </select>
              <button className="secondary" onClick={() => void act('session.list_worlds')}>
                Refresh Saves
              </button>
            </div>
          </div>

          <div className="row" style={{ fontSize: '0.82rem', color: 'var(--muted)' }}>
            <span>In World: <strong style={{ color: 'var(--text)' }}>{String(sess.in_world ?? false)}</strong></span>
            <span>LAN Port: <strong style={{ color: 'var(--accent)' }}>{String(sess.lan_port ?? 0)}</strong></span>
            <span>Screen: <strong style={{ color: 'var(--text)' }}>{String(sess.screen_class ?? 'Unknown')}</strong></span>
          </div>

          <div className="row">
            <input
              value={worldName}
              onChange={(e) => setWorldName(e.target.value)}
              placeholder="World Name"
              style={{ flex: 1, minWidth: 150 }}
            />
            <input
              value={worldSeed}
              onChange={(e) => setWorldSeed(e.target.value)}
              placeholder="Seed (optional)"
              style={{ width: 130 }}
            />
            <select value={worldMode} onChange={(e) => setWorldMode(e.target.value)}>
              <option value="survival">Survival</option>
              <option value="creative">Creative</option>
              <option value="adventure">Adventure</option>
            </select>
            <button
              className="primary"
              onClick={() =>
                void act('session.create_world', {
                  name: worldName,
                  seed: worldSeed,
                  gameMode: worldMode,
                  allowCommands: true,
                })
              }
            >
              Create &amp; Launch World
            </button>
          </div>

          {worlds.length > 0 && (
            <table>
              <thead>
                <tr>
                  <th>World Save</th>
                  <th>Mode</th>
                  <th>Folder</th>
                  <th>Launch</th>
                </tr>
              </thead>
              <tbody>
                {worlds.map((w) => (
                  <tr key={w.id}>
                    <td>{w.name}</td>
                    <td>{w.game_mode}</td>
                    <td><code>{w.id}</code></td>
                    <td>
                      <button
                        className="secondary"
                        onClick={() => void act('session.load_world', { worldId: w.id })}
                      >
                        Load World
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>

        {/* Open-to-LAN & Discovered LAN Broadcasts */}
        <div className="card">
          <div className="row" style={{ justifyContent: 'space-between' }}>
            <h2>LAN Worlds (:4445 Multicast)</h2>
            <div className="row">
              <input
                value={lanPort}
                onChange={(e) => setLanPort(e.target.value)}
                placeholder="Auto port"
                style={{ width: 100 }}
              />
              <button
                className="primary"
                onClick={() =>
                  void act('session.open_to_lan', {
                    port: lanPort ? parseInt(lanPort, 10) : 0,
                    gameMode: worldMode,
                    allowCommands: true,
                  })
                }
              >
                Open World to LAN
              </button>
              <button
                className="secondary"
                onClick={() => void act('session.scan_lan')}
              >
                Scan LAN
              </button>
            </div>
          </div>

          {discoveredLan.length === 0 ? (
            <p style={{ color: 'var(--muted)', margin: 0, fontSize: '0.85rem' }}>
              No LAN worlds announced yet. Click &ldquo;Open World to LAN&rdquo; while in singleplayer or open any LAN world on this network.
            </p>
          ) : (
            <table>
              <thead>
                <tr>
                  <th>MOTD</th>
                  <th>Address</th>
                  <th>Actions</th>
                </tr>
              </thead>
              <tbody>
                {discoveredLan.map((lw) => (
                  <tr key={lw.address}>
                    <td>{lw.motd}</td>
                    <td><code>{lw.address}</code></td>
                    <td className="row">
                      <button
                        className="secondary"
                        onClick={() =>
                          void act('session.connect_server', {
                            address: lw.address,
                            name: lw.motd,
                            lan: true,
                          })
                        }
                      >
                        Join (Client)
                      </button>
                      <button
                        className="primary"
                        onClick={async () => {
                          const r = await spawnProtocolBot({
                            bot_name: protoName,
                            role: 'all_in_one',
                            mc_addr: lw.address,
                            mc_version: '1.21.1',
                          });
                          setStatusLog(`Spawned Protocol Bot: ${JSON.stringify(r)}`);
                          onRefresh();
                        }}
                      >
                        Send Protocol Bot
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </div>

      {/* Right column: Multiplayer Server Join + Real FakePlayer & Headless Protocol Bot Spawners */}
      <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
        <div className="card">
          <h2>Multiplayer Server Direct Connect</h2>
          <div className="row">
            <input
              value={serverAddr}
              onChange={(e) => setServerAddr(e.target.value)}
              placeholder="play.example.com:25565"
              style={{ flex: 1 }}
            />
            <button
              className="primary"
              onClick={() =>
                void act('session.connect_server', { address: serverAddr, name: serverAddr, lan: false })
              }
            >
              Connect
            </button>
            <button
              className="secondary"
              onClick={() => void act('session.disconnect')}
            >
              Disconnect
            </button>
          </div>
        </div>

        <div className="card">
          <h2>Spawn In-World FakePlayer (ServerPlayer)</h2>
          <p style={{ color: 'var(--muted)', margin: 0, fontSize: '0.82rem' }}>
            Spawns a genuine Minecraft ServerPlayer body with full survival inventory, item pickup, chunk visibility, and mining/building.
          </p>
          <div className="row">
            <input
              value={fakeName}
              onChange={(e) => setFakeName(e.target.value)}
              placeholder="Bot Name (e.g. Kyro)"
              style={{ flex: 1 }}
            />
            <select value={fakeRole} onChange={(e) => setFakeRole(e.target.value)}>
              <option value="miner">miner</option>
              <option value="all_in_one">all_in_one</option>
              <option value="courier">courier</option>
              <option value="redstone">redstone</option>
              <option value="factory">factory</option>
              <option value="farmer">farmer</option>
              <option value="combat">combat</option>
            </select>
            <button
              className="primary"
              onClick={() =>
                void act('session.spawn_fake_player', { name: fakeName, role: fakeRole, distance: 4.0 })
              }
            >
              Spawn FakePlayer
            </button>
          </div>
        </div>

        <div className="card">
          <h2>Spawn Headless Protocol Bot</h2>
          <p style={{ color: 'var(--muted)', margin: 0, fontSize: '0.82rem' }}>
            Spawns a zero-GPU Rust <code>ProtocolBotClient</code> directly to any local, LAN, or multiplayer server.
          </p>
          <div className="row">
            <input
              value={protoName}
              onChange={(e) => setProtoName(e.target.value)}
              placeholder="Bot Name"
              style={{ width: 130 }}
            />
            <input
              value={protoAddr}
              onChange={(e) => setProtoAddr(e.target.value)}
              placeholder="127.0.0.1:25565"
              style={{ flex: 1 }}
            />
            <button
              className="primary"
              onClick={async () => {
                const res = await spawnProtocolBot({
                  bot_name: protoName,
                  role: 'all_in_one',
                  mc_addr: protoAddr,
                  mc_version: '1.21.1',
                });
                setStatusLog(`Spawned Protocol Bot -> ${JSON.stringify(res)}`);
                onRefresh();
              }}
            >
              Spawn Protocol
            </button>
          </div>
        </div>

        <div className="card">
          <h3>Connected Agents ({bots.length})</h3>
          {bots.map((b) => (
            <div key={b.bot_id} className="row" style={{ justifyContent: 'space-between', padding: '5px 8px', background: 'var(--panel-2)', borderRadius: 6 }}>
              <span style={{ fontSize: '0.84rem' }}>
                <strong>{b.bot_name}</strong> · {b.body_kind} ({b.mc_version})
              </span>
              <button
                className="secondary"
                onClick={async () => {
                  await disconnectBot(b.bot_name);
                  onRefresh();
                }}
              >
                Disconnect
              </button>
            </div>
          ))}
          <div style={{ fontSize: '0.78rem', color: 'var(--muted)', fontFamily: 'monospace' }}>
            {statusLog}
          </div>
        </div>
      </div>
    </main>
  );
};
