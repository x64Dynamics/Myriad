import React, { useEffect, useState } from 'react';
import {
  AiConfigView,
  ConnectedBot,
  fetchAiConfig,
  fetchBotState,
  sendBotAction,
  testAiConnection,
  updateAiConfig,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  aiConfig?: AiConfigView;
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
  onRefresh?: () => void;
}

export const BotSettingsDeck: React.FC<Props> = ({
  bots,
  aiConfig,
  selectedBot,
  onSelectBot,
  onRefresh,
}) => {
  const clientBots = bots.filter((b) => b.body_kind !== 'ServerPlugin');
  const activeName =
    selectedBot && clientBots.some((b) => b.bot_name === selectedBot)
      ? selectedBot
      : clientBots.find((b) => b.body_kind === 'HumanClient')?.bot_name ??
        clientBots[0]?.bot_name ??
        '';

  // AI Model & Community Config State
  const [aiBackend, setAiBackend] = useState(aiConfig?.backend ?? 'local_procedural');
  const [aiBaseUrl, setAiBaseUrl] = useState(aiConfig?.base_url ?? 'http://127.0.0.1:11434');
  const [aiModel, setAiModel] = useState(aiConfig?.model ?? 'qwen2.5:3b');
  const [aiApiKey, setAiApiKey] = useState('');
  const [autonomyEnabled, setAutonomyEnabled] = useState(aiConfig?.autonomy_enabled ?? true);
  const [chatterMode, setChatterMode] = useState(aiConfig?.chatter_mode ?? 'natural');
  const [aiBanner, setAiBanner] = useState<{ ok: boolean; text: string } | null>(null);

  // Minecraft Client & Video Settings State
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

  useEffect(() => {
    fetchAiConfig()
      .then((cfg) => {
        setAiBackend(cfg.backend);
        setAiBaseUrl(cfg.base_url);
        setAiModel(cfg.model);
        setAutonomyEnabled(cfg.autonomy_enabled);
        setChatterMode(cfg.chatter_mode);
      })
      .catch(() => {});
  }, []);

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

  const applyPreset = (preset: 'local_procedural' | 'ollama' | 'openai_compat') => {
    setAiBackend(preset);
    if (preset === 'local_procedural') {
      setAiBaseUrl('http://127.0.0.1:8765');
      setAiModel('procedural-offline');
    } else if (preset === 'ollama') {
      setAiBaseUrl('http://127.0.0.1:11434');
      setAiModel('qwen2.5:3b');
    } else {
      setAiBaseUrl('https://api.openai.com/v1');
      setAiModel('gpt-4o-mini');
    }
  };

  const saveAi = async () => {
    const updated = await updateAiConfig({
      backend: aiBackend,
      base_url: aiBaseUrl,
      model: aiModel,
      api_key: aiApiKey || undefined,
      autonomy_enabled: autonomyEnabled,
      chatter_mode: chatterMode,
    });
    setAiBanner({
      ok: true,
      text: `Saved AI config: ${updated.backend} (${updated.model}), chatter=${updated.chatter_mode}`,
    });
    onRefresh?.();
  };

  const runAiTest = async () => {
    setAiBanner({ ok: true, text: 'Testing model connection...' });
    try {
      const r = await testAiConnection();
      setAiBanner({
        ok: Boolean(r.ok),
        text: `[${r.provider}] ${r.latency_ms}ms — ${r.speaking_bot}: "${r.sample_reply}"`,
      });
    } catch (e) {
      setAiBanner({ ok: false, text: `AI test error: ${String(e)}` });
    }
  };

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
    <div className="split-even">
      {/* Left: AI Model & Community Behavior */}
      <div className="stack-col">
        <div className="card">
          <div className="card-header">
            <div>
              <h2>AI Model &amp; Community Behavior</h2>
              <div className="subtext">
                Configure procedural planning across Offline, Ollama, or OpenAI-compatible models
              </div>
            </div>
            <span className="tag sky">{aiBackend}</span>
          </div>

          <div className="row" style={{ gap: 6 }}>
            <button type="button" className="chip" onClick={() => applyPreset('local_procedural')}>
              Preset: Offline Procedural
            </button>
            <button type="button" className="chip" onClick={() => applyPreset('ollama')}>
              Preset: Ollama (qwen2.5:3b)
            </button>
            <button type="button" className="chip" onClick={() => applyPreset('openai_compat')}>
              Preset: OpenAI / vLLM / Gemini
            </button>
          </div>

          <div className="settings-grid">
            <label className="setting-row">
              <span>AI Reasoning Provider</span>
              <select value={aiBackend} onChange={(e) => setAiBackend(e.target.value)}>
                <option value="local_procedural">Local Procedural Engine (Offline)</option>
                <option value="ollama">Ollama Local LLM</option>
                <option value="openai_compat">OpenAI-Compatible (vLLM / llama.cpp / Cloud)</option>
              </select>
            </label>
            <label className="setting-row">
              <span>Model Name</span>
              <input value={aiModel} onChange={(e) => setAiModel(e.target.value)} placeholder="qwen2.5:3b" />
            </label>
            <label className="setting-row" style={{ gridColumn: '1 / -1' }}>
              <span>Endpoint Base URL</span>
              <input
                value={aiBaseUrl}
                onChange={(e) => setAiBaseUrl(e.target.value)}
                placeholder="http://127.0.0.1:11434"
              />
            </label>
            {aiBackend === 'openai_compat' && (
              <label className="setting-row" style={{ gridColumn: '1 / -1' }}>
                <span>API Key {aiConfig?.api_key_configured ? '(Saved — enter new to replace)' : '(optional for local servers)'}</span>
                <input
                  type="password"
                  value={aiApiKey}
                  onChange={(e) => setAiApiKey(e.target.value)}
                  placeholder="sk-..."
                />
              </label>
            )}
            <label className="setting-row">
              <span>Community Chatter</span>
              <select value={chatterMode} onChange={(e) => setChatterMode(e.target.value)}>
                <option value="natural">Natural (Subtle camp banter)</option>
                <option value="lively">Lively (More frequent updates)</option>
                <option value="off">Off (Silent unless addressed)</option>
              </select>
            </label>
            <label className="row" style={{ fontSize: '0.85rem', alignSelf: 'end', paddingBottom: 6 }}>
              <input
                type="checkbox"
                checked={autonomyEnabled}
                onChange={(e) => setAutonomyEnabled(e.target.checked)}
              />
              Idle Autonomous Exploration &amp; Chores
            </label>
          </div>

          <div className="row">
            <button className="primary" onClick={() => void saveAi()}>
              Save AI Config Live
            </button>
            <button className="secondary" onClick={() => void runAiTest()}>
              Test AI Model
            </button>
          </div>
          {aiBanner && <span className={`tag ${aiBanner.ok ? 'emerald' : 'coral'}`}>{aiBanner.text}</span>}
        </div>

        {/* Video Stream Encoder Card */}
        <div className="card">
          <h2>Live OpenGL Video Stream &amp; Headless Encoder</h2>
          <div className="settings-grid">
            <label className="row" style={{ fontSize: '0.85rem' }}>
              <input type="checkbox" checked={streamEnabled} onChange={(e) => setStreamEnabled(e.target.checked)} />
              Enable Live 3D Camera Stream
            </label>
            <label className="row" style={{ fontSize: '0.85rem' }}>
              <input type="checkbox" checked={headlessNoRender} onChange={(e) => setHeadlessNoRender(e.target.checked)} />
              Headless No-Render Mixin (zero GPU/audio)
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
        </div>
      </div>

      {/* Right: Minecraft Client Settings */}
      <div className="card">
        <div className="card-header">
          <div>
            <h2>Minecraft Client &amp; Bot Settings</h2>
            <div className="subtext">Apply live client &amp; render configuration without restarting</div>
          </div>
          <div className="row">
            <select value={activeName} onChange={(e) => onSelectBot(e.target.value)}>
              {clientBots.length === 0 && <option value="">No Client Selected</option>}
              {clientBots.map((b) => (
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
          <label className="row" style={{ fontSize: '0.85rem' }}>
            <input type="checkbox" checked={autoJump} onChange={(e) => setAutoJump(e.target.checked)} />
            Auto Jump
          </label>
          <label className="row" style={{ fontSize: '0.85rem' }}>
            <input type="checkbox" checked={bobView} onChange={(e) => setBobView(e.target.checked)} />
            View Bobbing
          </label>
          <label className="row" style={{ fontSize: '0.85rem' }}>
            <input type="checkbox" checked={pauseOnLostFocus} onChange={(e) => setPauseOnLostFocus(e.target.checked)} />
            Pause on Lost Focus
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

        {savedBanner && <span className="tag emerald">{savedBanner}</span>}
      </div>
    </div>
  );
};
