import React, { useCallback, useEffect, useState } from 'react';
import {
  botFrameUrl,
  ConnectedBot,
  fetchBotState,
  focusCamera,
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
  const camBots = bots.filter((b) => b.body_kind !== 'ServerPlugin');
  const activeName =
    selectedBot && camBots.some((b) => b.bot_name === selectedBot)
      ? selectedBot
      : camBots.find((b) => b.body_kind !== 'HumanClient')?.bot_name ??
        camBots[0]?.bot_name ??
        '';
  const activeBot = camBots.find((b) => b.bot_name === activeName);

  const [frameTick, setFrameTick] = useState(1);
  const [liveState, setLiveState] = useState<UniversalBotState | null>(null);
  const [textInput, setTextInput] = useState('');
  const [statusNote, setStatusNote] = useState('Select any agent to focus its live 3D camera or capture WASD');
  const [streamPaused, setStreamPaused] = useState(false);
  const [camPerspective, setCamPerspective] = useState<'FIRST_PERSON' | 'THIRD_PERSON_BACK' | 'THIRD_PERSON_FRONT'>('FIRST_PERSON');
  const [keyboardCapture, setKeyboardCapture] = useState(false);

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
    void loadUniversalState();
  }, [loadUniversalState]);

  useEffect(() => {
    if (!activeName) return;
    focusCamera(activeName, camPerspective).catch(() => {});
  }, [activeName, camPerspective]);

  useEffect(() => {
    if (!activeName || streamPaused) return;
    const id = window.setInterval(() => {
      setFrameTick((t) => t + 1);
    }, 260);
    return () => window.clearInterval(id);
  }, [activeName, streamPaused]);

  const dispatchAction = useCallback(
    async (kind: string, payload: Record<string, unknown> = {}) => {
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
    },
    [activeName, loadUniversalState, onRefresh],
  );

  // Interactive Keyboard KVM capture
  useEffect(() => {
    if (!keyboardCapture || !activeName) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
      const k = e.key.toLowerCase();
      if (['w', 'a', 's', 'd', ' '].includes(k) || e.key === 'Shift' || e.key === 'Control') {
        e.preventDefault();
        const mapped = e.key === ' ' ? 'space' : e.key === 'Shift' ? 'sneak' : e.key === 'Control' ? 'sprint' : k;
        void sendBotAction(activeName, 'input.controls', { keys: [mapped], durationMs: 320 });
      } else if (/^[1-9]$/.test(k)) {
        e.preventDefault();
        void sendBotAction(activeName, 'input.hotbar', { slot: parseInt(k, 10) - 1 });
      } else if (e.key === 'Escape') {
        setKeyboardCapture(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [keyboardCapture, activeName]);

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
  const screenClass =
    liveState?.gui?.screen_class ?? (activeBot?.dimension === 'minecraft:menu' ? 'TitleScreen' : 'InGameHUD');

  return (
    <div className="stack-col">
      {/* Multi-Cam Live Wall */}
      <div className="card">
        <div className="card-header">
          <div>
            <h2>Multi-Cam Live Wall ({camBots.length} Agents)</h2>
            <div className="subtext">Click any player or bot camera to focus real 3D OpenGL rendering</div>
          </div>
          <div className="row">
            <button className="secondary" onClick={() => setStreamPaused((p) => !p)}>
              {streamPaused ? 'Resume Feeds' : 'Pause Feeds'}
            </button>
            <button className="secondary" onClick={() => void dispatchAction('gui.inspect')}>
              Inspect Screen &amp; Slots
            </button>
          </div>
        </div>

        {camBots.length === 0 ? (
          <p className="subtext" style={{ margin: 0 }}>
            No live bots connected yet. Launch the Fabric client mod or spawn a FakePlayer / Protocol bot in Worlds &amp; Servers.
          </p>
        ) : (
          <div className="cam-wall">
            {camBots.map((b) => (
              <button
                key={b.bot_id}
                className={`cam-tile ${b.bot_name === activeName ? 'selected' : ''}`}
                onClick={() => {
                  onSelectBot(b.bot_name);
                  void focusCamera(b.bot_name, camPerspective);
                }}
              >
                <img
                  src={botFrameUrl(b.bot_name, frameTick, b.bot_name === activeName, camPerspective)}
                  alt={`${b.bot_name} live view`}
                  className="cam-thumb"
                />
                <div className="cam-meta">
                  <strong>{b.bot_name}</strong>
                  <span className={`tag ${b.camera_source === 'opengl_3d' ? 'sky' : ''}`}>
                    {b.camera_source === 'opengl_3d' ? '3D Live' : 'Voxel POV'}
                  </span>
                </div>
                <div className="cam-sub">
                  {b.pos.x.toFixed(1)}, {b.pos.y.toFixed(1)}, {b.pos.z.toFixed(1)} · {b.active_task ?? b.activity ?? 'Idle'}
                </div>
              </button>
            ))}
          </div>
        )}
      </div>

      {activeBot && (
        <div className="main-grid">
          {/* Primary KVM Live Viewport */}
          <div className="card">
            <div className="card-header">
              <div className="row">
                <h2>Live KVM Viewport: {activeBot.bot_name}</h2>
                <span className={`tag ${activeBot.camera_source === 'opengl_3d' ? 'sky' : 'emerald'}`}>
                  {activeBot.camera_source === 'opengl_3d' ? '3D OpenGL Live' : 'Voxel Terrain POV'}
                </span>
                <span className="tag">{screenClass}</span>
              </div>
              <div className="row">
                <button
                  className={`secondary ${keyboardCapture ? 'active-toggle' : ''}`}
                  onClick={() => setKeyboardCapture((k) => !k)}
                >
                  {keyboardCapture ? 'WASD Capture ON (ESC exits)' : 'Capture WASD Keys'}
                </button>
                <button className="secondary" onClick={() => void dispatchAction('gui.open', { screen: 'inventory' })}>
                  Inventory
                </button>
                <button className="secondary" onClick={() => void dispatchAction('gui.open', { screen: 'options' })}>
                  Options
                </button>
                <button className="secondary" onClick={() => void dispatchAction('gui.close')}>
                  Close GUI
                </button>
              </div>
            </div>

            <div className="kvm-viewport-wrap">
              <div className="kvm-hud-overlay">
                <div className="kvm-hud-pill">
                  <span className={`live-pulse ${streamPaused ? 'amber' : ''}`} />
                  <strong>{activeBot.bot_name}</strong>
                  <span className="mono" style={{ color: 'var(--text-secondary)' }}>
                    ({activeBot.pos.x.toFixed(1)}, {activeBot.pos.y.toFixed(1)}, {activeBot.pos.z.toFixed(1)})
                  </span>
                </div>
                <div className="kvm-hud-pill">
                  <span>HP {activeBot.health.toFixed(0)} · Food {activeBot.food}</span>
                  <span className="tag sky" style={{ padding: '1px 7px' }}>
                    {activeBot.camera_source === 'opengl_3d' ? '3D Live' : 'Voxel POV'}
                  </span>
                </div>
              </div>
              <img
                src={botFrameUrl(activeBot.bot_name, frameTick, true, camPerspective)}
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
                placeholder="Type GUI text, /command, or in-game message..."
                value={textInput}
                onChange={(e) => setTextInput(e.target.value)}
              />
              <button
                className="primary"
                onClick={() => void dispatchAction('gui.type', { text: textInput, replace: true })}
              >
                Type GUI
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
              <span className="subtext">Hotbar Slot:</span>
              <div className="row" style={{ gap: 5 }}>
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

            <div className="subtext mono">{statusNote}</div>
          </div>

          {/* Right Panel: Virtual Gamepad + Camera Mode + Screen Inspector */}
          <div className="stack-col">
            <div className="card">
              <div className="card-header">
                <h3>Camera &amp; Movement Controls</h3>
                <div className="row">
                  <button
                    className={`secondary ${camPerspective === 'FIRST_PERSON' ? 'active-toggle' : ''}`}
                    onClick={() => {
                      setCamPerspective('FIRST_PERSON');
                      void focusCamera(activeBot.bot_name, 'FIRST_PERSON');
                      void dispatchAction('input.look', { cameraType: 'FIRST_PERSON' });
                    }}
                  >
                    1st Person
                  </button>
                  <button
                    className={`secondary ${camPerspective === 'THIRD_PERSON_BACK' ? 'active-toggle' : ''}`}
                    onClick={() => {
                      setCamPerspective('THIRD_PERSON_BACK');
                      void focusCamera(activeBot.bot_name, 'THIRD_PERSON_BACK');
                      void dispatchAction('input.look', { cameraType: 'THIRD_PERSON_BACK' });
                    }}
                  >
                    3rd Back
                  </button>
                  <button
                    className={`secondary ${camPerspective === 'THIRD_PERSON_FRONT' ? 'active-toggle' : ''}`}
                    onClick={() => {
                      setCamPerspective('THIRD_PERSON_FRONT');
                      void focusCamera(activeBot.bot_name, 'THIRD_PERSON_FRONT');
                      void dispatchAction('input.look', { cameraType: 'THIRD_PERSON_FRONT' });
                    }}
                  >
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
                  <button className="danger" onClick={() => void dispatchAction('input.release_all')}>Stop</button>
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
                  <button className="secondary" onClick={() => void dispatchAction('input.look', { yaw: 0, pitch: 0 })}>Reset Look</button>
                </div>
              </div>
            </div>

            <div className="card">
              <div className="card-header">
                <h3>Screen Widgets ({widgets.length}) &amp; Slots ({slots.length})</h3>
                <button className="secondary" onClick={() => void dispatchAction('gui.inspect')}>
                  Refresh GUI Tree
                </button>
              </div>

              {widgets.length > 0 && (
                <div className="stack-col" style={{ maxHeight: 190, overflowY: 'auto', gap: 6 }}>
                  {widgets.map((w) => (
                    <div
                      key={w.index}
                      className="row"
                      style={{
                        justifyContent: 'space-between',
                        padding: '6px 9px',
                        background: 'var(--bg-elevated)',
                        borderRadius: 6,
                      }}
                    >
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
                        <th>Action</th>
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
                <p className="subtext" style={{ margin: 0 }}>
                  Active screen: <code>{screenClass}</code>. Open Inventory or Options above to inspect interactive widgets and container slots.
                </p>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
