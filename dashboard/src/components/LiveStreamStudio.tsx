import React, { useCallback, useEffect, useState } from 'react';
import {
  botFrameUrl,
  ConnectedBot,
  fetchBotState,
  sendBotAction,
  UniversalBotState,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
  onRefresh: () => void;
}

export const LiveStreamStudio: React.FC<Props> = ({
  bots,
  selectedBot,
  onSelectBot,
  onRefresh,
}) => {
  const activeName =
    selectedBot && bots.some((b) => b.bot_name === selectedBot)
      ? selectedBot
      : bots.find((b) => b.body_kind === 'HeadlessModdedClient')?.bot_name ??
        bots[0]?.bot_name ??
        '';
  const activeBot = bots.find((b) => b.bot_name === activeName);

  const [frameTick, setFrameTick] = useState(1);
  const [liveState, setLiveState] = useState<UniversalBotState | null>(null);
  const [textInput, setTextInput] = useState('');
  const [statusNote, setStatusNote] = useState('Click inside the live viewport to interact with GUIs or steer in-world');
  const [streamPaused, setStreamPaused] = useState(false);

  const loadUniversalState = useCallback(async () => {
    if (!activeName) return;
    try {
      const st = await fetchBotState(activeName);
      setLiveState(st);
    } catch {
      // Offline / no state yet
    }
  }, [activeName]);

  useEffect(() => {
    loadUniversalState();
  }, [loadUniversalState]);

  useEffect(() => {
    if (!activeName || streamPaused) return;
    const id = window.setInterval(() => {
      setFrameTick((t) => t + 1);
    }, 240);
    return () => window.clearInterval(id);
  }, [activeName, streamPaused]);

  const dispatchAction = async (kind: string, payload: Record<string, unknown> = {}) => {
    if (!activeName) return;
    setStatusNote(`Running ${kind}...`);
    try {
      const res = await sendBotAction(activeName, kind, payload);
      setStatusNote(`${kind}: ${JSON.stringify(res).slice(0, 140)}`);
      await loadUniversalState();
      onRefresh();
    } catch (err) {
      setStatusNote(`Action failed: ${String(err)}`);
    }
  };

  const handleViewportClick = (e: React.MouseEvent<HTMLImageElement>) => {
    if (!activeName) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const nx = rect.width > 0 ? Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width)) : 0.5;
    const ny = rect.height > 0 ? Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height)) : 0.5;

    const screenOpen = Boolean(liveState?.gui?.screen_open);
    if (screenOpen) {
      void dispatchAction('gui.click', { nx, ny, button: e.button === 2 ? 1 : 0 });
    } else {
      const dyaw = (nx - 0.5) * 45.0;
      const dpitch = (ny - 0.5) * 35.0;
      void dispatchAction('input.look', { relative: true, dyaw, dpitch });
    }
  };

  const widgets = liveState?.gui?.widgets ?? [];
  const slots = liveState?.gui?.slots ?? [];
  const screenClass = liveState?.gui?.screen_class ?? (activeBot?.dimension === 'minecraft:menu' ? 'TitleScreen' : 'InGameHUD');

  return (
    <main style={{ padding: 16, display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* Multi-Cam Wall */}
      <div className="card">
        <div className="row" style={{ justifyContent: 'space-between' }}>
          <h2>Multi-Cam Live Wall ({bots.length} Feeds)</h2>
          <div className="row">
            <button className="secondary" onClick={() => setStreamPaused((p) => !p)}>
              {streamPaused ? 'Resume Feeds' : 'Pause Polling'}
            </button>
            <button className="secondary" onClick={() => void dispatchAction('gui.inspect')}>
              Inspect Screen & Slots
            </button>
          </div>
        </div>

        {bots.length === 0 ? (
          <p style={{ color: 'var(--muted)', margin: 0 }}>
            No live bots connected yet. Launch the Fabric client mod or spawn a Protocol bot in the Worlds, Servers &amp; LAN tab.
          </p>
        ) : (
          <div className="cam-wall">
            {bots.map((b) => (
              <button
                key={b.bot_id}
                className={`cam-tile ${b.bot_name === activeName ? 'selected' : ''}`}
                onClick={() => onSelectBot(b.bot_name)}
              >
                <img
                  src={botFrameUrl(b.bot_name, frameTick)}
                  alt={`${b.bot_name} live view`}
                  className="cam-thumb"
                />
                <div className="cam-meta">
                  <strong>{b.bot_name}</strong>
                  <span>{b.body_kind}</span>
                </div>
                <div className="cam-sub">
                  {b.pos.x.toFixed(1)}, {b.pos.y.toFixed(1)}, {b.pos.z.toFixed(1)} · {b.active_task ?? 'Idle'}
                </div>
              </button>
            ))}
          </div>
        )}
      </div>

      {activeBot && (
        <div className="main-grid" style={{ padding: 0 }}>
          {/* Primary KVM Live Viewport */}
          <div className="card">
            <div className="row" style={{ justifyContent: 'space-between' }}>
              <div className="row">
                <h2>Live KVM Viewport: {activeBot.bot_name}</h2>
                <span className="pill accent">{screenClass}</span>
                <span className="pill">{activeBot.body_kind}</span>
              </div>
              <div className="row">
                <button className="secondary" onClick={() => void dispatchAction('gui.open', { screen: 'inventory' })}>
                  Inventory
                </button>
                <button className="secondary" onClick={() => void dispatchAction('gui.open', { screen: 'options' })}>
                  Options
                </button>
                <button className="secondary" onClick={() => void dispatchAction('gui.open', { screen: 'pause' })}>
                  Pause Menu
                </button>
                <button className="secondary" onClick={() => void dispatchAction('gui.close')}>
                  Close GUI (ESC)
                </button>
              </div>
            </div>

            <div className="kvm-viewport-wrap">
              <img
                src={botFrameUrl(activeBot.bot_name, frameTick)}
                alt={`${activeBot.bot_name} KVM live stream`}
                className="kvm-viewport"
                onClick={handleViewportClick}
                onContextMenu={(e) => {
                  e.preventDefault();
                  handleViewportClick(e);
                }}
              />
            </div>

            {/* Text, Command & Chat Input */}
            <div className="row">
              <input
                style={{ flex: 1, minWidth: 220 }}
                placeholder="Type world name, search filter, /command, or chat message..."
                value={textInput}
                onChange={(e) => setTextInput(e.target.value)}
              />
              <button
                className="primary"
                onClick={() => void dispatchAction('gui.type', { text: textInput, replace: true })}
              >
                Type into GUI
              </button>
              <button
                className="secondary"
                onClick={() => void dispatchAction('input.command', { command: textInput })}
              >
                Run /command
              </button>
              <button
                className="secondary"
                onClick={() => void dispatchAction('input.chat', { message: textInput })}
              >
                Send Chat
              </button>
            </div>

            {/* Hotbar Strip */}
            <div className="row" style={{ justifyContent: 'space-between' }}>
              <span style={{ fontSize: '0.82rem', color: 'var(--muted)' }}>Hotbar Select:</span>
              <div className="row">
                {[0, 1, 2, 3, 4, 5, 6, 7, 8].map((slot) => (
                  <button
                    key={slot}
                    className="secondary"
                    style={{ minWidth: 34, padding: '5px 8px' }}
                    onClick={() => void dispatchAction('input.hotbar', { slot })}
                  >
                    {slot + 1}
                  </button>
                ))}
              </div>
            </div>

            <div style={{ fontSize: '0.78rem', color: 'var(--muted)', fontFamily: 'monospace' }}>
              {statusNote}
            </div>
          </div>

          {/* Right Panel: Virtual Gamepad + Screen Widget / Container Slot Inspector */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <div className="card">
              <div className="row" style={{ justifyContent: 'space-between' }}>
                <h3>Controls &amp; Camera Deck</h3>
                <div className="row">
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { cameraType: 'FIRST_PERSON' })}>
                    1st Person
                  </button>
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { cameraType: 'THIRD_PERSON_BACK' })}>
                    3rd Back
                  </button>
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { cameraType: 'THIRD_PERSON_FRONT' })}>
                    3rd Front
                  </button>
                </div>
              </div>

              <div className="kvm-pad-grid">
                <div className="dpad">
                  <button className="secondary" onClick={() => void dispatchAction('input.controls', { keys: ['forward', 'sprint'], durationMs: 500 })}>Sprint</button>
                  <button className="primary" onClick={() => void dispatchAction('input.controls', { keys: ['w'], durationMs: 450 })}>W</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.controls', { keys: ['space'], durationMs: 250 })}>Jump</button>
                  <button className="primary" onClick={() => void dispatchAction('input.controls', { keys: ['a'], durationMs: 450 })}>A</button>
                  <button className="primary" onClick={() => void dispatchAction('input.controls', { keys: ['s'], durationMs: 450 })}>S</button>
                  <button className="primary" onClick={() => void dispatchAction('input.controls', { keys: ['d'], durationMs: 450 })}>D</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.controls', { keys: ['sneak'], durationMs: 600 })}>Sneak</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.release_all')}>Stop</button>
                  <button className="secondary" onClick={() => void dispatchAction('gui.key', { keyCode: 256 })}>ESC</button>
                </div>

                <div className="dpad">
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { relative: true, dyaw: 0, dpitch: -12 })}>Look Up</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.dig')}>Dig / Hit</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.use_item')}>Use / Place</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { relative: true, dyaw: -20, dpitch: 0 })}>Turn L</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { relative: true, dyaw: 0, dpitch: 12 })}>Look Dn</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { relative: true, dyaw: 20, dpitch: 0 })}>Turn R</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.drop', { all: false })}>Drop 1</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { relative: true, dyaw: 180, dpitch: 0 })}>180°</button>
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { yaw: 0, pitch: 0 })}>Reset Cam</button>
                </div>
              </div>
            </div>

            <div className="card">
              <div className="row" style={{ justifyContent: 'space-between' }}>
                <h3>Screen Widgets ({widgets.length}) &amp; Slots ({slots.length})</h3>
                <button className="secondary" onClick={() => void dispatchAction('gui.inspect')}>
                  Refresh GUI Tree
                </button>
              </div>

              {widgets.length > 0 && (
                <div style={{ maxHeight: 190, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 6 }}>
                  {widgets.map((w) => (
                    <div key={w.index} className="row" style={{ justifyContent: 'space-between', padding: '5px 8px', background: 'var(--panel-2)', borderRadius: 6 }}>
                      <span style={{ fontSize: '0.82rem' }}>
                        <strong>#{w.index}</strong> [{w.class}] {w.text || w.value || '(untitled)'}
                      </span>
                      <button
                        className="secondary"
                        disabled={!w.active}
                        onClick={() => void dispatchAction('gui.click_widget', { index: w.index })}
                      >
                        Click
                      </button>
                    </div>
                  ))}
                </div>
              )}

              {slots.length > 0 && (
                <div style={{ maxHeight: 190, overflowY: 'auto' }}>
                  <table>
                    <thead>
                      <tr>
                        <th>Slot</th>
                        <th>Item</th>
                        <th>Qty</th>
                        <th>Click</th>
                      </tr>
                    </thead>
                    <tbody>
                      {slots.map((s) => (
                        <tr key={s.index}>
                          <td>#{s.index}</td>
                          <td><code>{s.item}</code></td>
                          <td>{s.count}</td>
                          <td className="row">
                            <button
                              className="secondary"
                              onClick={() => void dispatchAction('gui.click_slot', { slot: s.index, button: 0, mode: 'PICKUP' })}
                            >
                              Pick
                            </button>
                            <button
                              className="secondary"
                              onClick={() => void dispatchAction('gui.click_slot', { slot: s.index, button: 0, mode: 'QUICK_MOVE' })}
                            >
                              Shift
                            </button>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}

              {widgets.length === 0 && slots.length === 0 && (
                <p style={{ color: 'var(--muted)', margin: 0, fontSize: '0.84rem' }}>
                  Active screen: <code>{screenClass}</code>. Click &ldquo;Inventory&rdquo;, &ldquo;Options&rdquo;, or &ldquo;Inspect Screen &amp; Slots&rdquo; to inspect widgets and container slots.
                </p>
              )}
            </div>
          </div>
        </div>
      )}
    </main>
  );
};
