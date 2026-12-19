// The server's account API (sync-server/src/accounts.js). Signed in is a cookie the page can't read; a change also
// sends X-ProDealer, which the server wants so another site can't make one.

export class SignedOut extends Error {}

export async function api(path, { method = 'GET', body } = {}) {
  const res = await fetch(path, {
    method,
    credentials: 'same-origin',
    cache: 'no-store',
    headers: {
      accept: 'application/json',
      ...(method === 'GET' ? {} : { 'x-prodealer': '1' }),
      ...(body === undefined ? {} : { 'content-type': 'application/json' }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  let data = null;
  try { data = await res.json(); } catch { /* none */ }
  if (res.status === 401) throw new SignedOut(data?.error || 'signed out');
  if (!res.ok) throw new Error(data?.error || `the server said ${res.status}`);
  return data;
}

const DAY = 86400000;

/** "just now", "5 min ago", "3 h ago", "yesterday", "Dec 4" */
export function ago(ms) {
  if (!ms) return 'never';
  const d = Date.now() - ms;
  if (d < 60000) return 'just now';
  if (d < 3600000) return `${Math.round(d / 60000)} min ago`;
  if (d < DAY) return `${Math.round(d / 3600000)} h ago`;
  if (d < 2 * DAY) return 'yesterday';
  if (d < 7 * DAY) return `${Math.floor(d / DAY)} days ago`;
  return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

export const roleLabel = (r) => ({ owner: 'Owner', admin: 'Store admin', tech: 'Technician' }[r] || r);

/** "stable", "beta", "beta/rust-rewrite" → what people call them */
export function channelLabel(c) {
  if (!c || c === 'latest' || c === 'stable') return 'Stable';
  if (c === 'beta') return 'Newest beta';
  return `Beta · ${c.replace(/^beta\//, '').replace(/-+/g, ' ')}`;
}

/** A Workbench link: opens the app on this RO and page (the app finds the VIN itself, from Xtime) */
export function openLink(report) {
  const q = new URLSearchParams();
  if (report.ro) q.set('ro', report.ro);
  if (report.vehicle) q.set('vehicle', report.vehicle);
  if (report.place) q.set('place', report.place);
  return `workbench://open?${q}`;
}

/** A report's page, said plainly: from its place (what the app sent), else its screen */
export function placeLabel(report) {
  let p = null;
  try { p = report.place ? JSON.parse(report.place) : null; } catch { /* none */ }
  return p?.label || report.screen || '';
}

/** The launcher's version order: 1.2.3 < 1.2.4-beta.1 < 1.2.4 (as sync-server/src/releases.js) */
export function compareVersions(a, b) {
  const parse = (v) => {
    const s = String(v || '').replace(/^v/, '');
    const at = s.indexOf('-');
    return [(at < 0 ? s : s.slice(0, at)).split('.').map((n) => parseInt(n, 10) || 0), at < 0 ? [] : s.slice(at + 1).split('.')];
  };
  const [[x, xp], [y, yp]] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if ((x[i] || 0) !== (y[i] || 0)) return Math.sign((x[i] || 0) - (y[i] || 0));
  if (!xp.length || !yp.length) return xp.length === yp.length ? 0 : xp.length ? -1 : 1;
  for (let i = 0; i < Math.max(xp.length, yp.length); i++) {
    if (i >= xp.length) return -1;
    if (i >= yp.length) return 1;
    const [p, q] = [xp[i], yp[i]];
    const [pn, qn] = [/^\d+$/.test(p), /^\d+$/.test(q)];
    const o = pn && qn ? Math.sign(Number(p) - Number(q)) : pn ? -1 : qn ? 1 : p < q ? -1 : p > q ? 1 : 0;
    if (o) return o;
  }
  return 0;
}

/** The newest stable version (what an up-to-date computer is on), or '' */
export async function newestStable() {
  try {
    const r = await fetch('/updates/latest/workbench.json', { cache: 'no-store' });
    return r.ok ? (await r.json()).version || '' : '';
  } catch {
    return '';
  }
}

/** "Dec 1 – 15" */
export function period(start, end) {
  const a = new Date(start), b = new Date(end - 1);
  const m = (d) => d.toLocaleDateString(undefined, { month: 'short' });
  return m(a) === m(b) ? `${m(a)} ${a.getDate()} – ${b.getDate()}` : `${m(a)} ${a.getDate()} – ${m(b)} ${b.getDate()}`;
}