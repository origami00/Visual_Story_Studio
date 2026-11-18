import { createRoot } from 'react-dom/client';
import { useState } from 'react';
import { apply, frames, read, sameOriginPath, type Accepted } from './protocol';
import './style.css';

let bearer: string | null = null;
let csrf: string | null = null;
// Synthetic tab identity only; credentials never enter browser storage.
const scope = sessionStorage.getItem('t04-tab') ?? crypto.randomUUID();
sessionStorage.setItem('t04-tab', scope);

async function api(path: string, init: RequestInit = {}) {
  const headers = new Headers(init.headers);
  if (bearer) headers.set('Authorization', `Bearer ${bearer}`);
  if (init.method && init.method !== 'GET' && csrf) headers.set('X-CSRF-Token', csrf);
  return fetch(sameOriginPath(path, location.origin), { ...init, headers, credentials: 'omit', redirect: 'error' });
}
async function pair() {
  const response = await api('/api/pair', { method: 'POST' });
  if (!response.ok) throw new Error(`pair ${response.status}`);
  const result = await response.json();
  bearer = result.bearer;
  csrf = result.csrf;
}
async function stream(mode = 'live', cursor?: string) {
  const response = await api(`/api/events?mode=${mode}`, { headers: cursor ? { 'Last-Event-ID': cursor } : {} });
  if (!response.ok) return response.status;
  const reader = response.body!.getReader();
  const decoder = new TextDecoder();
  let pending = '';
  while (true) {
    const chunk = await reader.read();
    pending += decoder.decode(chunk.value, { stream: !chunk.done });
    let boundary: number;
    while ((boundary = pending.indexOf('\n\n')) >= 0) {
      const block = pending.slice(0, boundary + 2);
      pending = pending.slice(boundary + 2);
      for (const next of frames(block)) await apply(scope, next);
    }
    if (chunk.done) break;
  }
  return response.status;
}
const fixture = { pair, stream, api, read: () => read(scope), apply: (next: Accepted, abort = false) => apply(scope, next, abort), scope };
declare global { interface Window { fixture: typeof fixture } }
window.fixture = fixture;

function App() {
  const [status, setStatus] = useState('Unauthenticated synthetic fixture');
  return <main><h1>T04 synthetic probe</h1><p role="status">{status}</p><button onClick={async () => { await pair(); setStatus('Paired in memory'); }}>Pair synthetic session</button><button onClick={async () => { await stream(); setStatus('Live stream committed'); }}>Read synthetic stream</button><p>Compatibility evidence only. Production integration requires its own review.</p></main>;
}
createRoot(document.getElementById('root')!).render(<App />);
