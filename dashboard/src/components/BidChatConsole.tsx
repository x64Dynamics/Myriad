import React, { useEffect, useRef, useState } from 'react';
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
  'hey kyro how is camp?',
  'kyro chop 4 oak logs then craft oak planks and bring them to me',
  'kingo come to me',
  'kingo follow me',
  'explore nearby',
  'sort base chests',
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
  const feedRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const el = feedRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [chat.length]);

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
    if (recorderRef.current && recorderRef.current.state === 'recording') {
      recorderRef.current.stop();
      setListening(false);
      return;
    }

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
            // offline safe
          }
          setListening(false);
        };
        recorder.start();
        return;
      } catch {
        // Fall through
      }
    }

    const SpeechRec =
      (window as unknown as Record<string, unknown>).webkitSpeechRecognition ||
      (window as unknown as Record<string, unknown>).SpeechRecognition;
    if (!SpeechRec) {
      setInput('hey kyro come here');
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
      if (transcript) void submit(transcript);
    };
    rec.onerror = () => setListening(false);
    rec.start();
  };

  const openApprovals = pendingApprovals.filter((a) => a.status === 'pending');

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2>Community Chat &amp; Procedural Tasks</h2>
          <div className="subtext">Natural conversation or multi-step procedural objectives</div>
        </div>
        <span className="tag emerald">Procedural AI + HTN</span>
      </div>

      {openApprovals.length > 0 && (
        <div className="stack-col" style={{ gap: 8 }}>
          {openApprovals.map((ap) => (
            <div key={ap.approval_id} className="approval-banner">
              <div style={{ fontSize: '0.83rem' }}>
                <strong style={{ color: 'var(--accent-amber)' }}>
                  Safety Approval #{ap.approval_id}:
                </strong>{' '}
                {ap.action_summary} ({ap.qty}x <code>{ap.item_id}</code>)
              </div>
              <div className="row">
                <button className="primary" onClick={() => void handleApproval(ap.approval_id, true)}>
                  Approve
                </button>
                <button className="danger" onClick={() => void handleApproval(ap.approval_id, false)}>
                  Deny
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {htnPlans.length > 0 && (
        <div className="stack-col" style={{ gap: 8 }}>
          {htnPlans.slice(0, 3).map((plan) => (
            <div key={plan.plan_id} className="htn-card">
              <div className="row" style={{ justifyContent: 'space-between' }}>
                <strong style={{ fontSize: '0.83rem' }}>
                  HTN [{plan.bot_name}]: {plan.title}
                </strong>
                <span className={`tag ${plan.status === 'running' ? 'sky' : 'emerald'}`}>
                  {plan.detour_injected ? 'Detoured · ' : ''}
                  {Math.min(plan.current_step + 1, plan.steps.length)}/{plan.steps.length} ({plan.status})
                </span>
              </div>
              <div className="row" style={{ gap: 5 }}>
                {plan.steps.map((st, idx) => (
                  <span
                    key={idx}
                    className={`tag ${
                      st.status === 'Completed' ? 'emerald' : st.status === 'Running' ? 'sky' : ''
                    }`}
                  >
                    {st.status === 'Completed' ? '✓ ' : st.status === 'Running' ? '● ' : '○ '}
                    {st.label}
                  </span>
                ))}
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="row" style={{ gap: 6 }}>
        {PRESETS.map((p) => (
          <button className="chip" key={p} onClick={() => void submit(p)}>
            {p}
          </button>
        ))}
      </div>

      <div className="chat-feed" ref={feedRef}>
        {chat.length === 0 ? (
          <div className="subtext">
            Say hello, ask where someone is, or request multi-step tasks like gathering, crafting, following, or coordinates.
          </div>
        ) : (
          chat.map((c) => (
            <div className={`chat-msg ${c.kind}`} key={c.id}>
              <div className="chat-meta">
                <strong style={{ color: 'var(--text-primary)' }}>{c.sender}</strong>
                <span className={`tag ${c.kind === 'player' ? 'sky' : c.kind === 'alert' ? 'amber' : 'emerald'}`}>
                  {c.kind}
                </span>
              </div>
              <div>{c.text}</div>
            </div>
          ))
        )}
      </div>

      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault();
          void submit(input);
        }}
      >
        <input
          style={{ flex: 1 }}
          placeholder="Message bots naturally (e.g. 'kyro chop 4 oak logs then craft planks')..."
          value={input}
          onChange={(e) => setInput(e.target.value)}
        />
        <button type="button" className="secondary" onClick={() => void handleVoicePush()}>
          {listening ? 'Stop Mic' : 'Voice'}
        </button>
        <button type="submit" className="primary">
          Send
        </button>
      </form>
    </div>
  );
};
