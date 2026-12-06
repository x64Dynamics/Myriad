import React, { useState } from 'react';
import { ChatFeedEntry, sendCommand } from '../api/client';

interface Props {
  chat: ChatFeedEntry[];
  onCommandSent: () => void;
}

const PRESETS = [
  'my inventory is full can someone come to me',
  'sort all chests at base by category',
  'compare strategies for iron',
  'keep 128 lv circuits in stock',
  'status',
];

export const BidChatConsole: React.FC<Props> = ({ chat, onCommandSent }) => {
  const [input, setInput] = useState('');
  const [listening, setListening] = useState(false);

  const submit = async (text: string) => {
    const trimmed = text.trim();
    if (!trimmed) return;
    setInput('');
    await sendCommand(trimmed);
    onCommandSent();
  };

  const handleVoicePush = () => {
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

  return (
    <div className="card">
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <h2>Team Chat & Contract Net Feed</h2>
        <span className="pill online">Offline NLU &lt;5ms</span>
      </div>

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
            Send a natural-language instruction below to watch Contract Net bidding in real time.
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
          {listening ? 'Listening...' : 'Voice Mic'}
        </button>
        <button type="submit" className="primary">
          Send
        </button>
      </form>
    </div>
  );
};
