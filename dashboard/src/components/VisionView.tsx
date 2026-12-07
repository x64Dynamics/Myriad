import React, { useEffect, useState } from 'react';
import {
  botFrameUrl,
  clearCameraFocus,
  ConnectedBot,
  focusCamera,
} from '../api/client';

interface Props {
  bots: ConnectedBot[];
  selectedBot: string | null;
  onSelectBot: (name: string) => void;
}

export const VisionView: React.FC<Props> = ({ bots, selectedBot, onSelectBot }) => {
  const cameraBots = bots.filter((b) => b.body_kind !== 'ServerPlugin');
  const active =
    cameraBots.find((b) => b.bot_name === selectedBot) ?? cameraBots[0] ?? null;
  const activeName = active?.bot_name ?? 'DevPlayer';

  const [cameraType, setCameraType] = useState<'FIRST_PERSON' | 'THIRD_PERSON'>('FIRST_PERSON');
  const [tick, setTick] = useState(0);

  useEffect(() => {
    const id = window.setInterval(() => setTick((t) => t + 1), 600);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    if (!activeName) return;
    void focusCamera(activeName, cameraType).catch(() => {});
  }, [activeName, cameraType]);

  return (
    <div className="stack-col">
      <div className="panel">
        <div className="panel-head">
          <div>
            <h2>Live Agent Camera Vision - {activeName}</h2>
            <p className="subtext">
              Read-only live 3D OpenGL offscreen camera stream with automatic voxel POV fallback.
            </p>
          </div>
          <div className="row">
            <span className={`tag ${active?.camera_source === 'opengl_3d' ? 'emerald' : 'sky'}`}>
              {active?.camera_source === 'opengl_3d' ? 'Live 3D OpenGL' : 'Voxel Raycast POV'}
            </span>
            <button
              type="button"
              className={cameraType === 'FIRST_PERSON' ? 'primary' : ''}
              onClick={() => setCameraType('FIRST_PERSON')}
            >
              First Person
            </button>
            <button
              type="button"
              className={cameraType === 'THIRD_PERSON' ? 'primary' : ''}
              onClick={() => setCameraType('THIRD_PERSON')}
            >
              Third Person
            </button>
            <button type="button" onClick={() => void clearCameraFocus().catch(() => {})}>
              Release Focus
            </button>
          </div>
        </div>

        <div className="camera-stage">
          {cameraBots.length === 0 ? (
            <span className="subtext">Connect a Minecraft client or spawn an agent to stream vision frames.</span>
          ) : (
            <img
              src={botFrameUrl(activeName, tick, true, cameraType)}
              alt={`Live view from ${activeName}`}
            />
          )}
        </div>
      </div>

      {cameraBots.length > 0 && (
        <div className="panel">
          <div className="panel-head">
            <h2>Multi-Agent Perspective Wall</h2>
            <span className="subtext">Select any entity to switch main camera focus.</span>
          </div>
          <div className="thumb-grid">
            {cameraBots.map((b) => (
              <button
                key={b.bot_id}
                type="button"
                className={`thumb-card ${b.bot_name === activeName ? 'active' : ''}`}
                onClick={() => onSelectBot(b.bot_name)}
              >
                <img
                  src={botFrameUrl(b.bot_name, Math.floor(tick / 2), false, 'FIRST_PERSON')}
                  alt={`${b.bot_name} feed`}
                />
                <div className="thumb-meta">
                  <strong>{b.bot_name}</strong>
                  <span className="mono num">
                    ({Math.round(b.pos.x)}, {Math.round(b.pos.z)})
                  </span>
                </div>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
