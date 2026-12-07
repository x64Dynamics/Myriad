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
  const clientCandidates = bots.filter(
    (b) => b.body_kind === 'HumanClient' || b.body_kind === 'HeadlessModdedClient'
  );
  const clientBot =
    clientCandidates.find((b) => b.bot_name === selectedBot) ??
    clientCandidates[0] ??
    bots.find((b) => b.bot_name === selectedBot && b.body_kind !== 'ServerPlugin') ??
    bots[0];
  const hostName = clientBot?.bot_name ?? '';
  const serverCoordinator = bots.find((b) => b.body_kind === 'ServerPlugin') ?? clientBot;

  const [state, setState] = useState<UniversalBotState | null>(null);
  const [discoveredLan, setDiscoveredLan] = useState<LanWorldEntry[]>(lanWorlds);
  const [worldName, setWorldName] = useState('Myriad World');
  const [worldSeed, setWorldSeed] = useState('');
  const [worldMode, setWorldMode] = useState('survival');
  const [lanPort, setLanPort] = useState('');
  const [serverAddr, setServerAddr] = useState('127.0.0.1:25565');
  const [fakeName, setFakeName] = useState('Kyro');
  const [fakeRole, setFakeRole] = useState('all_in_one');
  const [protoName, setProtoName] = useState('ScoutProto');
  const [protoAddr, setProtoAddr] = useState('127.0.0.1:25565');
  const [statusLog, setStatusLog] = useState(
    'Ready for singleplayer worlds, Open-to-LAN, multiplayer servers, or bot spawning.'
  );

  useEffect(() => {
    setDiscoveredLan(lanWorlds);
  }, [lanWorlds]);

  const reloadSession = async () => {
    if (hostName) {
      try {
        const st = await fetchBotState(hostName);
        setState(st);
      } catch {
        // ignore transient offline state
      }
    }
    try {
      const lan = await fetchLanWorlds();
      if (lan.length > 0) {
        setDiscoveredLan(lan);
        if (!protoAddr || protoAddr === '127.0.0.1:25565') {
          setProtoAddr(lan[0].address);
        }
      }
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    void reloadSession();
  }, [hostName]);

  const act = async (
    kind: string,
    payload: Record<string, unknown> = {},
    targetName: string = hostName
  ) => {
    if (!targetName) {
      setStatusLog('No connected Minecraft client or server coordinator available.');
      return;
    }
    setStatusLog(`Executing ${kind} on ${targetName}...`);
    try {
      const res = await sendBotAction(targetName, kind, payload, 4000);
      setStatusLog(`${kind} -> ${JSON.stringify(res).slice(0, 180)}`);
      await reloadSession();
      onRefresh();
    } catch (err) {
      setStatusLog(`${kind} error: ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  const worlds = state?.worlds?.worlds ?? [];
  const sess = state?.session ?? {};

  return (
    <div className="split-even">
      <div className="stack-col">
        {/* Singleplayer Worlds & Host Client */}
        <div className="card">
          <div className="card-header">
            <div>
              <h2>Singleplayer Worlds &amp; Host Client</h2>
              <p className="subtext">Create worlds, load saves, or route client connections.</p>
            </div>
            <div className="row">
              <select
                aria-label="Host client selector"
                value={hostName}
                onChange={(e) => onSelectBot(e.target.value)}
              >
                {bots.length === 0 && <option value="">No Host Bot Connected</option>}
                {(clientCandidates.length > 0 ? clientCandidates : bots).map((b) => (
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

          <div className="row">
            <span className={`tag ${sess.in_world ? 'emerald' : ''}`}>
              In World: {String(sess.in_world ?? false)}
            </span>
            <span className="tag sky mono">
              LAN Port: {String(sess.lan_port ?? 0)}
            </span>
            <span className="tag">
              Screen: {String(sess.screen_class ?? 'Unknown')}
            </span>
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
                    <td><span className="tag">{w.game_mode}</span></td>
                    <td><span className="mono">{w.id}</span></td>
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
          <div className="card-header">
            <div>
              <h2>LAN Worlds (:4445 Multicast)</h2>
              <p className="subtext">Broadcast active singleplayer worlds or scan LAN sessions.</p>
            </div>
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
              <button className="secondary" onClick={() => void act('session.scan_lan')}>
                Scan LAN
              </button>
            </div>
          </div>

          {discoveredLan.length === 0 ? (
            <p className="subtext">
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
                    <td><span className="mono">{lw.address}</span></td>
                    <td>
                      <div className="row">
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
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </div>

      {/* Right column: Multiplayer Server Join + Real FakePlayer & Headless Protocol Bot Spawners */}
      <div className="stack-col">
        <div className="card">
          <div className="card-header">
            <div>
              <h2>Multiplayer Server Direct Connect</h2>
              <p className="subtext">Connect or disconnect the active Fabric client instance.</p>
            </div>
          </div>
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
            <button className="secondary" onClick={() => void act('session.disconnect')}>
              Disconnect
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2>Spawn In-World FakePlayer (ServerPlayer)</h2>
              <p className="subtext">
                Spawns a physical Fabric ServerPlayer entity with survival inventory, chunk streaming, and movement.
              </p>
            </div>
          </div>
          <div className="row">
            <input
              value={fakeName}
              onChange={(e) => setFakeName(e.target.value)}
              placeholder="Bot Name (e.g. Kyro)"
              style={{ flex: 1 }}
            />
            <select value={fakeRole} onChange={(e) => setFakeRole(e.target.value)}>
              <option value="all_in_one">all_in_one</option>
              <option value="miner">miner</option>
              <option value="courier">courier</option>
              <option value="redstone">redstone</option>
              <option value="factory">factory</option>
              <option value="farmer">farmer</option>
              <option value="combat">combat</option>
            </select>
            <button
              className="primary"
              onClick={() =>
                void act(
                  'session.spawn_fake_player',
                  { name: fakeName, role: fakeRole, distance: 4.0 },
                  serverCoordinator?.bot_name ?? hostName
                )
              }
            >
              Spawn FakePlayer
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2>Spawn Headless Protocol Bot</h2>
              <p className="subtext">
                Connects a zero-GPU Rust <span className="mono">ProtocolBotClient</span> directly to any local, LAN, or dedicated server.
              </p>
            </div>
          </div>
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
          <div className="card-header">
            <h3>Connected Bodies &amp; Coordinators</h3>
            <span className="tag sky">{bots.length} online</span>
          </div>
          <div className="stack-col" style={{ gap: 8 }}>
            {bots.map((b) => (
              <div
                key={b.bot_id}
                className="row"
                style={{
                  justifyContent: 'space-between',
                  padding: '8px 10px',
                  background: 'rgba(255,255,255,0.03)',
                  borderRadius: 'var(--radius-sm)',
                  border: '1px solid var(--border-subtle)',
                }}
              >
                <div className="row">
                  <strong style={{ fontSize: '0.84rem' }}>{b.bot_name}</strong>
                  <span className={`tag ${b.body_kind === 'HumanClient' ? 'amber' : 'sky'}`}>{b.body_kind}</span>
                  <span className="subtext mono">{b.mc_version}</span>
                </div>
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
          </div>
          <div
            className="mono"
            style={{
              fontSize: '0.74rem',
              color: 'var(--text-secondary)',
              background: 'var(--bg-elevated)',
              border: '1px solid var(--border-subtle)',
              borderRadius: 'var(--radius-sm)',
              padding: '8px 10px',
            }}
          >
            {statusLog}
          </div>
        </div>
      </div>
    </div>
  );
};
