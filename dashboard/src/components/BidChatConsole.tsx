import React, { useRef, useState } from 'react';
import {
  ChatFeedEntry,
  HtnPlanDto,
  PendingApprovalDto,
  resolveApproval,
  sendCommand,
  transcribeVoiceBlob,
} from '../api/client';

interface Props {
  chat: ChatFeedEntry[];
  htnPlans?: HtnPlanDto[];
  pendingApprovals?: PendingApprovalDto[];
  onCommandSent: () => void;
}

const PRESETS = [
  'my inventory is full can someone come to me',
  'sort all chests at base by category',
  'craft 1 nether star',
  'compare strategies for iron',
  'keep 128 lv circuits in stock',
  'status',
];

export const BidChatConsole: React.FC<Props> = ({
  chat,
  htnPlans = [],
  pendingApprovals = [],
  onCommandSent,
}) => {
  const [input, setInput] = useState('');
  const [listening, setListening] = useState(false);
  const recorderRef = useRef<MediaRecorder | null>(null);

  const submit = async (text: string) => {
    const trimmed = text.trim();
    if (!trimmed) return;
    setInput('');
    await sendCommand(trimmed);
    onCommandSent();
  };

  const handleApproval = async (id: string, approved: boolean) => {
    await resolveApproval(id, approved);
    onCommandSent();
  };

  const handleVoicePush = async () => {
    // 1. Toggle off active MediaRecorder if currently recording
    if (recorderRef.current && recorderRef.current.state === 'recording') {
      recorderRef.current.stop();
      setListening(false);
      return;
    }

    // 2. Prefer MediaRecorder -> Brain /api/voice/transcribe when mic hardware exists
    if (navigator.mediaDevices?.getUserMedia && typeof MediaRecorder !== 'undefined') {
      try {
        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        const chunks: BlobPart[] = [];
        const recorder = new MediaRecorder(stream);
        recorderRef.current = recorder;
        setListening(true);
        recorder.ondataavailable = (ev) => {
          if (ev.data.size > 0) chunks.push(ev.data);
        };
        recorder.onstop = async () => {
          stream.getTracks().forEach((t) => t.stop());
          const blob = new Blob(chunks, { type: 'audio/webm' });
          try {
            const stt = await transcribeVoiceBlob(blob);
            if (stt.transcript) await submit(stt.transcript);
          } catch {
            // fallback to preset prompt on offline node
          }
          setListening(false);
        };
        recorder.start();
        return;
      } catch {
        // Fall through to Web Speech API
      }
    }

    const SpeechRec = (window as unknown as Record<string, unknown>).webkitSpeechRecognition ||
      (window as unknown as Record<string, unknown>).SpeechRecognition;
    if (!SpeechRec) {
      setInput('my inventory is full can someone come to me');
      return;
    }
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const rec = new (SpeechRec as any)();
    rec.lang = 'en-US';
    setListening(true);
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    rec.onresult = (ev: any) => {
      const transcript = ev.results?.[0]?.[0]?.transcript ?? '';
      setListening(false);
      if (transcript) submit(transcript);
    };
    rec.onerror = () => setListening(false);
    rec.start();
  };

  const openApprovals = pendingApprovals.filter((a) => a.status === 'pending');

  return (
    <div className="card">
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <h2>Team Chat, Safety Gates &amp; HTN Execution</h2>
        <span className="pill online">Offline NLU &lt;5ms</span>
      </div>

      {openApprovals.length > 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          {openApprovals.map((ap) => (
            <div
              key={ap.approval_id}
              style={{
                padding: '9px 11px',
                borderRadius: 8,
                background: 'rgba(251, 191, 36, 0.1)',
                border: '1px solid rgba(251, 191, 36, 0.45)',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 8,
                flexWrap: 'wrap',
              }}
            >
              <div style={{ fontSize: '0.82rem' }}>
                <strong style={{ color: 'var(--amber)' }}>Safety Approval #{ap.approval_id}:</strong>{' '}
                {ap.action_summary} ({ap.qty}x <code>{ap.item_id}</code>)
              </div>
              <div className="row">
                <button className="primary" style={{ padding: '4px 10px', fontSize: '0.78rem' }} onClick={() => handleApproval(ap.approval_id, true)}>
                  Approve
                </button>
                <button className="secondary" style={{ padding: '4px 10px', fontSize: '0.78rem', color: 'var(--red)' }} onClick={() => handleApproval(ap.approval_id, false)}>
                  Deny
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {htnPlans.length > 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          {htnPlans.slice(0, 3).map((plan) => (
            <div
              key={plan.plan_id}
              style={{
                padding: '8px 10px',
                borderRadius: 8,
                background: 'var(--panel-2)',
                border: '1px solid var(--border)',
                fontSize: '0.8rem',
              }}
            >
              <div className="row" style={{ justifyContent: 'space-between', marginBottom: 4 }}>
                <strong>
                  HTN [{plan.bot_name}]: {plan.title}
                </strong>
                <span className={`pill ${plan.status === 'running' ? 'accent' : 'online'}`}>
                  {plan.detour_injected ? 'Detoured • ' : ''}
                  {Math.min(plan.current_step + 1, plan.steps.length)}/{plan.steps.length} ({plan.status})
                </span>
              </div>
              <div className="row" style={{ gap: 4 }}>
                {plan.steps.map((st, idx) => (
                  <span
                    key={idx}
                    className={`pill ${st.status === 'Completed' ? 'online' : st.status === 'Running' ? 'accent' : ''}`}
                    style={{ fontSize: '0.7rem', padding: '2px 7px' }}
                  >
                    {st.label}
                  </span>
                ))}
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="row">
        {PRESETS.map((p) => (
          <button className="secondary" key={p} onClick={() => submit(p)} style={{ fontSize: '0.76rem' }}>
            {p}
          </button>
        ))}
      </div>

      <div className="chat-feed">
        {chat.length === 0 ? (
          <div style={{ color: 'var(--muted)', fontSize: '0.85rem' }}>
            Send a natural-language instruction below to watch Contract Net bidding &amp; HTN stages in real time.
          </div>
        ) : (
          chat.map((c) => (
            <div className={`chat-item ${c.kind}`} key={c.id}>
              <strong>{c.sender}:</strong> {c.text}
            </div>
          ))
        )}
      </div>

      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault();
          submit(input);
        }}
      >
        <input
          style={{ flex: 1 }}
          placeholder="Command bots naturally (e.g. 'my inventory is full can someone come to me')..."
          value={input}
          onChange={(e) => setInput(e.target.value)}
        />
        <button type="button" className="secondary" onClick={handleVoicePush}>
          {listening ? 'Stop Mic...' : 'Voice Mic'}
        </button>
        <button type="submit" className="primary">
          Send
        </button>
      </form>
    </div>
  );
};
