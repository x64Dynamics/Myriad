import React, { useEffect, useState } from 'react';
import { ConnectedBot, fetchBotState, sendBotAction } from '../api/client';

interface Props {
  bots: ConnectedBot[];
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
}

export const BotSettingsDeck: React.FC<Props> = ({ bots, selectedBot, onSelectBot }) => {
  const activeName =
    selectedBot && bots.some((b) => b.bot_name === selectedBot)
      ? selectedBot
      : bots.find((b) => b.body_kind === 'HeadlessModdedClient')?.bot_name ??
        bots[0]?.bot_name ??
        '';

  const [fov, setFov] = useState(70);
  const [renderDistance, setRenderDistance] = useState(8);
  const [simulationDistance, setSimulationDistance] = useState(6);
  const [guiScale, setGuiScale] = useState(2);
  const [gamma, setGamma] = useState(0.5);
  const [maxFps, setMaxFps] = useState(60);
  const [masterVolume, setMasterVolume] = useState(0.0);
  const [autoJump, setAutoJump] = useState(false);
  const [bobView, setBobView] = useState(true);
  const [pauseOnLostFocus, setPauseOnLostFocus] = useState(false);
  const [cameraType, setCameraType] = useState('FIRST_PERSON');
  const [streamEnabled, setStreamEnabled] = useState(true);
  const [streamFps, setStreamFps] = useState(5);
  const [streamWidth, setStreamWidth] = useState(640);
  const [headlessNoRender, setHeadlessNoRender] = useState(false);
  const [savedBanner, setSavedBanner] = useState('');

  const hydrateFromMap = (s: Record<string, unknown>) => {
    if (typeof s.fov === 'number') setFov(s.fov);
    if (typeof s.renderDistance === 'number') setRenderDistance(s.renderDistance);
    if (typeof s.simulationDistance === 'number') setSimulationDistance(s.simulationDistance);
    if (typeof s.guiScale === 'number') setGuiScale(s.guiScale);
    if (typeof s.gamma === 'number') setGamma(s.gamma);
    if (typeof s.maxFps === 'number') setMaxFps(s.maxFps);
    if (typeof s.masterVolume === 'number') setMasterVolume(s.masterVolume);
    if (typeof s.autoJump === 'boolean') setAutoJump(s.autoJump);
    if (typeof s.bobView === 'boolean') setBobView(s.bobView);
    if (typeof s.pauseOnLostFocus === 'boolean') setPauseOnLostFocus(s.pauseOnLostFocus);
    if (typeof s.cameraType === 'string') setCameraType(s.cameraType);
    if (typeof s.streamEnabled === 'boolean') setStreamEnabled(s.streamEnabled);
    if (typeof s.streamFps === 'number') setStreamFps(s.streamFps);
    if (typeof s.streamWidth === 'number') setStreamWidth(s.streamWidth);
    if (typeof s.headlessNoRender === 'boolean') setHeadlessNoRender(s.headlessNoRender);
  };

  useEffect(() => {
    if (!activeName) return;
    fetchBotState(activeName)
      .then((st) => hydrateFromMap(st.settings ?? {}))
      .catch(() => {});
  }, [activeName]);

  const applyAllSettings = async () => {
    if (!activeName) return;
    const res = await sendBotAction(activeName, 'settings.set', {
      fov,
      renderDistance,
      simulationDistance,
      guiScale,
      gamma,
      maxFps,
      masterVolume,
      autoJump,
      bobView,
      pauseOnLostFocus,
      cameraType,
      streamEnabled,
      streamFps,
      streamWidth,
      headlessNoRender,
    });
    hydrateFromMap(res);
    setSavedBanner(`Applied settings to ${activeName} at ${new Date().toLocaleTimeString()}`);
  };

  return (
    <main className="main-grid">
      <div className="card">
        <div className="row" style={{ justifyContent: 'space-between' }}>
          <h2>Minecraft Client &amp; Bot Settings</h2>
          <div className="row">
            <select value={activeName} onChange={(e) => onSelectBot(e.target.value)}>
              {bots.length === 0 && <option value="">No Bot Selected</option>}
              {bots.map((b) => (
                <option key={b.bot_id} value={b.bot_name}>
                  {b.bot_name} ({b.body_kind})
                </option>
              ))}
            </select>
            <button
              className="secondary"
              onClick={async () => {
                if (!activeName) return;
                const s = await sendBotAction(activeName, 'settings.get');
                hydrateFromMap(s);
              }}
            >
              Pull Live Settings
            </button>
          </div>
        </div>

        <div className="settings-grid">
          <label className="setting-row">
            <span>FOV ({fov}°)</span>
            <input type="range" min={30} max={110} value={fov} onChange={(e) => setFov(parseInt(e.target.value, 10))} />
          </label>
          <label className="setting-row">
            <span>Render Distance ({renderDistance} chunks)</span>
            <input type="range" min={2} max={32} value={renderDistance} onChange={(e) => setRenderDistance(parseInt(e.target.value, 10))} />
          </label>
          <label className="setting-row">
            <span>Simulation Distance ({simulationDistance} chunks)</span>
            <input type="range" min={5} max={32} value={simulationDistance} onChange={(e) => setSimulationDistance(parseInt(e.target.value, 10))} />
          </label>
          <label className="setting-row">
            <span>GUI Scale ({guiScale === 0 ? 'Auto' : guiScale})</span>
            <input type="range" min={0} max={4} value={guiScale} onChange={(e) => setGuiScale(parseInt(e.target.value, 10))} />
          </label>
          <label className="setting-row">
            <span>Brightness / Gamma ({Math.round(gamma * 100)}%)</span>
            <input type="range" min={0} max={1} step={0.05} value={gamma} onChange={(e) => setGamma(parseFloat(e.target.value))} />
          </label>
          <label className="setting-row">
            <span>Max FPS ({maxFps})</span>
            <input type="range" min={10} max={260} step={10} value={maxFps} onChange={(e) => setMaxFps(parseInt(e.target.value, 10))} />
          </label>
          <label className="setting-row">
            <span>Master Volume ({Math.round(masterVolume * 100)}%)</span>
            <input type="range" min={0} max={1} step={0.05} value={masterVolume} onChange={(e) => setMasterVolume(parseFloat(e.target.value))} />
          </label>
          <label className="setting-row">
            <span>Camera Perspective</span>
            <select value={cameraType} onChange={(e) => setCameraType(e.target.value)}>
              <option value="FIRST_PERSON">First Person POV</option>
              <option value="THIRD_PERSON_BACK">Third Person Back</option>
              <option value="THIRD_PERSON_FRONT">Third Person Front</option>
            </select>
          </label>
        </div>

        <div className="row" style={{ gap: 18 }}>
          <label className="row" style={{ fontSize: '0.86rem' }}>
            <input type="checkbox" checked={autoJump} onChange={(e) => setAutoJump(e.target.checked)} />
            Auto Jump
          </label>
          <label className="row" style={{ fontSize: '0.86rem' }}>
            <input type="checkbox" checked={bobView} onChange={(e) => setBobView(e.target.checked)} />
            View Bobbing
          </label>
          <label className="row" style={{ fontSize: '0.86rem' }}>
            <input type="checkbox" checked={pauseOnLostFocus} onChange={(e) => setPauseOnLostFocus(e.target.checked)} />
            Pause on Lost Focus
          </label>
        </div>
      </div>

      <div className="card">
        <h2>Live OpenGL Video Stream &amp; Headless Encoder</h2>
        <div className="settings-grid">
          <label className="row" style={{ fontSize: '0.86rem' }}>
            <input type="checkbox" checked={streamEnabled} onChange={(e) => setStreamEnabled(e.target.checked)} />
            Enable Live Frame Streaming
          </label>
          <label className="row" style={{ fontSize: '0.86rem' }}>
            <input type="checkbox" checked={headlessNoRender} onChange={(e) => setHeadlessNoRender(e.target.checked)} />
            Headless No-Render Mixin (zero 3D/audio overhead)
          </label>
          <label className="setting-row">
            <span>Stream FPS ({streamFps} fps)</span>
            <input type="range" min={1} max={30} value={streamFps} onChange={(e) => setStreamFps(parseInt(e.target.value, 10))} />
          </label>
          <label className="setting-row">
            <span>Frame Width ({streamWidth} px)</span>
            <input type="range" min={240} max={1280} step={40} value={streamWidth} onChange={(e) => setStreamWidth(parseInt(e.target.value, 10))} />
          </label>
        </div>

        <div className="row">
          <button className="primary" onClick={() => void applyAllSettings()}>
            Apply Settings Live
          </button>
          <button
            className="secondary"
            onClick={() => activeName && void sendBotAction(activeName, 'gui.open', { screen: 'options' })}
          >
            Open Vanilla Options Screen
          </button>
        </div>

        {savedBanner && <span className="pill online">{savedBanner}</span>}
      </div>
    </main>
  );
};
