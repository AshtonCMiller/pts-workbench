// ProDealer accounts: everyone who uses Workbench has one, made by the app in the background (no sign-up).
//
// Who you are: your Xtime store ID and employee number (the same two the app's sync already works from). Each
// computer (and each Workbench profile on it) has a random secret of its own, the device secret, kept in the
// computer's keyring; the server keeps only its SHA-256. The app checks in when it starts and every hour:
//
//   POST /v1/account/checkin   { device, store, dealer, emp, name, computer, version, channel, platform,
//                                hours?: { share, periods: [{ start, end, flagged, ros }] } }
//                              -> { role, trusted, name }
//
// A new computer for an account is trusted straight away, unless the account is a store admin's or the owner's:
// then it's trusted once one of that account's trusted computers, the owner, or a store admin says so (on the
// website), so nobody gets admin rights just by typing someone's employee number into Settings. A computer that
// isn't trusted still checks in; it just can't sign anyone in to the website.
//
// Signing in to prodealer.works (no passwords): the website asks for a code, the app approves it.
//   POST /v1/auth/start                     -> { code, poll }       the website shows the code (and a link that
//                                                                   opens Workbench on it: workbench://approve?code=)
//   POST /v1/account/approve { device, code } -> { ok }             the app, from a trusted computer
//   POST /v1/auth/poll { poll }             -> { done } + cookie    the website, every couple of seconds
//   POST /v1/auth/logout
//
// The website, signed in (the pd_session cookie; changes also need the header X-ProDealer: 1, which another site
// can't send):
//   GET    /v1/me                              your account and computers
//   GET    /v1/admin/overview?store=           a store's people, computers, versions, activity, shared hours
//                                              (store admins: their own store; the owner: any, and every store)
//   GET    /v1/admin/versions                  the owner: which versions are out, and on how many computers
//   PATCH  /v1/admin/accounts/<id> { role }    owner · admin · tech (admins: in their store, never the owner)
//   PATCH  /v1/admin/devices/<id> { trusted }  trust a computer (or take it back)
//   DELETE /v1/admin/devices/<id>              forget a computer
//   GET    /v1/admin/reports                   feedback (the owner: all; a store admin: their store's)
//   PATCH / DELETE /v1/admin/reports/<id>      the owner
//
//   POST /v1/account/claim-owner { device }   Authorization: Bearer ADMIN_KEY: the Feedback password makes this
//                                              computer's account the owner (Settings › About › Admin mode)
//
// Hours: every check-in carries the person's flagged hours for this pay period and the last (totals, and how many
// ROs), readable by their store's admins (and later its dispatchers). Nothing else from their hours, and never a
// VIN or customer details. (`hours.share: false` from an older app deletes what was shared.)

import { releaseOverview, compareVersions } from './releases.js';

const json = (body, status = 200, headers = {}) => new Response(JSON.stringify(body), {
  status,
  headers: { 'content-type': 'application/json', 'cache-control': 'no-store', ...headers },
});
const text = (v, max) => String(v ?? '').replace(/\u0000/g, '').trim().slice(0, max);
const SECRET = /^[a-f0-9]{64}$/;
const ROLES = ['owner', 'admin', 'tech'];
const DAY = 86400000;
const SESSION_DAYS = 30;
const CODE_MINUTES = 10;
// (no 0/O, 1/I/L: easy to read out and type)
const CODE_LETTERS = 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';

async function sha256(s) {
  const d = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(s));
  return [...new Uint8Array(d)].map((b) => b.toString(16).padStart(2, '0')).join('');
}
function randomHex(bytes) {
  return [...crypto.getRandomValues(new Uint8Array(bytes))].map((b) => b.toString(16).padStart(2, '0')).join('');
}
function randomCode() {
  const r = crypto.getRandomValues(new Uint8Array(8));
  const s = [...r].map((b) => CODE_LETTERS[b % CODE_LETTERS.length]).join('');
  return `${s.slice(0, 4)}-${s.slice(4)}`;
}
/** "2026-12-19", the dealership's day (Central time) */
function today(ms = Date.now()) {
  return new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Chicago' }).format(new Date(ms));
}
async function body(request, max = 32 * 1024) {
  if (Number(request.headers.get('content-length') || 0) > max) return null;
  try { return await request.json(); } catch { return null; }
}
function sameKey(a, b) {
  const x = new TextEncoder().encode(String(a)), y = new TextEncoder().encode(String(b));
  if (x.length !== y.length) return false;
  let d = 0;
  for (let i = 0; i < x.length; i++) d |= x[i] ^ y[i];
  return d === 0;
}
function cookie(request, name) {
  for (const part of (request.headers.get('cookie') || '').split(';')) {
    const [k, ...v] = part.trim().split('=');
    if (k === name) return v.join('=');
  }
  return '';
}

/** The account's ID, from the store and employee number */
export const accountId = (store, emp) => sha256(`account|${store.trim()}|${emp.trim()}`);

/** The device a secret belongs to (and its account), or null */
export async function deviceOf(env, secret) {
  if (!SECRET.test(String(secret || ''))) return null;
  return env.DB.prepare(`SELECT d.id AS device_id, d.trusted, a.* FROM devices d JOIN accounts a ON a.id = d.account
    WHERE d.token = ?`).bind(await sha256(secret)).first();
}

/** Who's signed in on the website (their account), or null */
async function sessionOf(request, env) {
  const token = cookie(request, 'pd_session');
  if (!SECRET.test(token)) return null;
  const s = await env.DB.prepare(`SELECT a.*, s.token AS session FROM sessions s JOIN accounts a ON a.id = s.account
    WHERE s.token = ? AND s.expires_at > ?`).bind(await sha256(token), Date.now()).first();
  return s || null;
}

// ---------- the app ----------

async function checkin(request, env) {
  const b = await body(request);
  const store = text(b?.store, 40), emp = text(b?.emp, 40);
  if (!b || !SECRET.test(String(b.device || '')) || !store || !emp) return json({ error: 'bad request' }, 400);
  const now = Date.now();
  const token = await sha256(b.device);
  const id = await accountId(store, emp);
  const name = text(b.name, 80);

  let acct = await env.DB.prepare('SELECT * FROM accounts WHERE id = ?').bind(id).first();
  if (!acct) {
    await env.DB.prepare(`INSERT INTO accounts (id, store, dealer, emp, name, role, share_hours, created_at, seen_at)
      VALUES (?, ?, ?, ?, ?, 'tech', 0, ?, ?) ON CONFLICT(id) DO NOTHING`)
      .bind(id, store, text(b.dealer, 20), emp, name, now, now).run();
    acct = await env.DB.prepare('SELECT * FROM accounts WHERE id = ?').bind(id).first();
  }

  const device = await env.DB.prepare('SELECT * FROM devices WHERE token = ?').bind(token).first();
  let trusted;
  const fields = [text(b.computer, 80), text(b.version, 40), text(b.channel, 60), text(b.platform, 60)];
  if (device && device.account === id) {
    trusted = device.trusted;
    // (a field left out keeps what it was)
    await env.DB.prepare(`UPDATE devices SET computer = COALESCE(NULLIF(?, ''), computer), version = COALESCE(NULLIF(?, ''), version),
      channel = COALESCE(NULLIF(?, ''), channel), platform = COALESCE(NULLIF(?, ''), platform), seen_at = ? WHERE token = ?`)
      .bind(...fields, now, token).run();
  } else {
    // a new computer (or this one's secret now used for another account: it starts again)
    if (device) await env.DB.prepare('DELETE FROM devices WHERE token = ?').bind(token).run();
    const others = await env.DB.prepare('SELECT COUNT(*) AS n FROM devices WHERE account = ? AND trusted = 1').bind(id).first();
    trusted = acct.role === 'tech' || !others?.n ? 1 : 0;
    await env.DB.prepare(`INSERT INTO devices (token, account, computer, version, channel, platform, trusted, created_at, seen_at)
      VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`).bind(token, id, ...fields, trusted, now, now).run();
  }

  // (its name and P&A code only from a trusted computer: an untrusted one can't rename the account)
  if (trusted) {
    await env.DB.prepare(`UPDATE accounts SET seen_at = ?, name = CASE WHEN ? = '' THEN name ELSE ? END,
      dealer = CASE WHEN ? = '' THEN dealer ELSE ? END WHERE id = ?`)
      .bind(now, name, name, text(b.dealer, 20), text(b.dealer, 20), id).run();
    await env.DB.prepare('INSERT INTO activity (account, day) VALUES (?, ?) ON CONFLICT DO NOTHING').bind(id, today(now)).run();
  }

  // hours, when they're shared (only from a trusted computer: it's what their admins will see)
  if (b.hours && typeof b.hours === 'object' && trusted) {
    if (b.hours.share) {
      await env.DB.prepare('UPDATE accounts SET share_hours = 1 WHERE id = ?').bind(id).run();
      for (const p of (Array.isArray(b.hours.periods) ? b.hours.periods : []).slice(0, 4)) {
        const start = Number(p?.start), end = Number(p?.end), flagged = Number(p?.flagged), ros = Number(p?.ros) || 0;
        if (!Number.isFinite(start) || !Number.isFinite(end) || !Number.isFinite(flagged) || end <= start) continue;
        await env.DB.prepare(`INSERT INTO hours_shared (account, period_start, period_end, flagged, ros, updated_at)
          VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(account, period_start) DO UPDATE SET period_end = excluded.period_end,
          flagged = excluded.flagged, ros = excluded.ros, updated_at = excluded.updated_at`)
          .bind(id, start, end, Math.round(flagged * 100) / 100, Math.max(0, Math.round(ros)), now).run();
      }
    } else {
      await env.DB.batch([
        env.DB.prepare('UPDATE accounts SET share_hours = 0 WHERE id = ?').bind(id),
        env.DB.prepare('DELETE FROM hours_shared WHERE account = ?').bind(id),
      ]);
    }
  }
  return json({ role: acct.role, trusted: !!trusted, name: (trusted && name) || acct.name });
}

async function approve(request, env) {
  const b = await body(request);
  const me = await deviceOf(env, b?.device);
  if (!me) return json({ error: 'this computer has no account yet' }, 401);
  if (!me.trusted) return json({ error: 'this computer is waiting to be trusted' }, 403);
  const code = text(b?.code, 12).toUpperCase().replace(/[^A-Z0-9]/g, '');
  if (code.length !== 8) return json({ error: 'bad code' }, 400);
  const r = await env.DB.prepare(`UPDATE sign_ins SET account = ?, approved_at = ? WHERE code = ? AND account IS NULL AND created_at > ?`)
    .bind(me.id, Date.now(), `${code.slice(0, 4)}-${code.slice(4)}`, Date.now() - CODE_MINUTES * 60000).run();
  return r.meta.changes ? json({ ok: true }) : json({ error: "that code isn't waiting (it may have run out)" }, 404);
}

async function claimOwner(request, env) {
  const got = (request.headers.get('authorization') || '').replace(/^Bearer\s+/i, '');
  if (!env.ADMIN_KEY || !got || !sameKey(got, env.ADMIN_KEY)) return json({ error: 'not allowed' }, 401);
  const b = await body(request);
  const me = await deviceOf(env, b?.device);
  if (!me) return json({ error: 'this computer has no account yet' }, 404);
  await env.DB.batch([
    env.DB.prepare("UPDATE accounts SET role = 'owner' WHERE id = ?").bind(me.id),
    env.DB.prepare('UPDATE devices SET trusted = 1 WHERE id = ?').bind(me.device_id),
  ]);
  return json({ ok: true });
}

// ---------- signing in on the website ----------

async function start(env) {
  const now = Date.now();
  await env.DB.prepare('DELETE FROM sign_ins WHERE created_at < ?').bind(now - CODE_MINUTES * 60000).run();
  const poll = randomHex(32);
  for (let i = 0; i < 5; i++) {
    const code = randomCode();
    const r = await env.DB.prepare('INSERT INTO sign_ins (code, poll, created_at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING')
      .bind(code, await sha256(poll), now).run();
    if (r.meta.changes) return json({ code, poll, minutes: CODE_MINUTES });
  }
  return json({ error: 'try again' }, 503);
}

async function poll(request, env) {
  const b = await body(request);
  if (!SECRET.test(String(b?.poll || ''))) return json({ error: 'bad request' }, 400);
  const row = await env.DB.prepare('SELECT * FROM sign_ins WHERE poll = ?').bind(await sha256(b.poll)).first();
  if (!row || row.created_at < Date.now() - CODE_MINUTES * 60000) return json({ error: 'expired' }, 410);
  if (!row.account) return json({ done: false });
  await env.DB.prepare('DELETE FROM sign_ins WHERE code = ?').bind(row.code).run();
  const token = randomHex(32), now = Date.now();
  await env.DB.prepare('INSERT INTO sessions (token, account, created_at, expires_at, agent) VALUES (?, ?, ?, ?, ?)')
    .bind(await sha256(token), row.account, now, now + SESSION_DAYS * DAY, text(request.headers.get('user-agent'), 200)).run();
  return json({ done: true }, 200, {
    'set-cookie': `pd_session=${token}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=${SESSION_DAYS * 86400}`,
  });
}

async function logout(request, env, me) {
  if (me) await env.DB.prepare('DELETE FROM sessions WHERE token = ?').bind(me.session).run();
  return json({ ok: true }, 200, { 'set-cookie': 'pd_session=; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=0' });
}

// ---------- the website, signed in ----------

const publicAccount = (a) => ({
  id: a.id, name: a.name, store: a.store, dealer: a.dealer, emp: a.emp, role: a.role,
  share_hours: !!a.share_hours, created_at: a.created_at, seen_at: a.seen_at,
});
const publicDevice = (d) => ({
  id: d.id, computer: d.computer, version: d.version, channel: d.channel, platform: d.platform,
  trusted: !!d.trusted, created_at: d.created_at, seen_at: d.seen_at,
});

async function meInfo(env, me) {
  const { results } = await env.DB.prepare('SELECT * FROM devices WHERE account = ? ORDER BY seen_at DESC').bind(me.id).all();
  return json({ account: publicAccount(me), devices: (results || []).map(publicDevice) });
}

/** The store an admin may look at (the owner: the one asked for, or their own) */
function storeFor(me, asked) {
  if (me.role === 'owner') return asked || me.store;
  return me.store;
}

async function overview(env, me, url) {
  const store = storeFor(me, text(url.searchParams.get('store'), 40));
  const since30 = today(Date.now() - 29 * DAY);
  const [people, devices, hours, activity] = await Promise.all([
    env.DB.prepare('SELECT * FROM accounts WHERE store = ? ORDER BY seen_at DESC').bind(store).all(),
    env.DB.prepare(`SELECT d.* FROM devices d JOIN accounts a ON a.id = d.account WHERE a.store = ? ORDER BY d.seen_at DESC`).bind(store).all(),
    env.DB.prepare(`SELECT h.* FROM hours_shared h JOIN accounts a ON a.id = h.account WHERE a.store = ? AND a.share_hours = 1
      ORDER BY h.period_start DESC`).bind(store).all(),
    env.DB.prepare(`SELECT v.day, COUNT(*) AS n FROM activity v JOIN accounts a ON a.id = v.account WHERE a.store = ? AND v.day >= ?
      GROUP BY v.day ORDER BY v.day`).bind(store, since30).all(),
  ]);
  const byAccount = (list) => {
    const m = new Map();
    for (const x of list.results || []) {
      if (!m.has(x.account)) m.set(x.account, []);
      m.get(x.account).push(x);
    }
    return m;
  };
  const devs = byAccount(devices), hrs = byAccount(hours);
  const list = (people.results || []).map((a) => ({
    ...publicAccount(a),
    devices: (devs.get(a.id) || []).map(publicDevice),
    hours: a.share_hours
      ? (hrs.get(a.id) || []).slice(0, 2).map((h) => ({ start: h.period_start, end: h.period_end, flagged: h.flagged, ros: h.ros, updated_at: h.updated_at }))
      : null,
  }));
  // versions in use here (computers seen in the last 30 days)
  const fresh = Date.now() - 30 * DAY;
  const counts = new Map();
  for (const d of devices.results || []) {
    if (d.seen_at < fresh) continue;
    const k = `${d.version}|${d.channel}`;
    counts.set(k, (counts.get(k) || 0) + 1);
  }
  const versions = [...counts].map(([k, n]) => {
    const [version, channel] = k.split('|');
    return { version, channel, devices: n };
  }).sort((a, b) => compareVersions(b.version, a.version));
  const out = {
    store,
    dealer: list.find((p) => p.dealer)?.dealer || '',
    people: list,
    activity: activity.results || [],
    versions,
  };
  if (me.role === 'owner') {
    const { results } = await env.DB.prepare(`SELECT store, MAX(dealer) AS dealer, COUNT(*) AS people,
      SUM(CASE WHEN seen_at > ? THEN 1 ELSE 0 END) AS active7 FROM accounts GROUP BY store ORDER BY people DESC`)
      .bind(Date.now() - 7 * DAY).all();
    out.stores = results || [];
  }
  return json(out);
}

async function versions(env) {
  const fresh = Date.now() - 30 * DAY;
  const [{ results }, out] = await Promise.all([
    env.DB.prepare(`SELECT d.version, d.channel, COUNT(*) AS devices, COUNT(DISTINCT d.account) AS people,
      COUNT(DISTINCT a.store) AS stores FROM devices d JOIN accounts a ON a.id = d.account WHERE d.seen_at > ?
      GROUP BY d.version, d.channel`).bind(fresh).all(),
    releaseOverview(env),
  ]);
  const inUse = (results || []).sort((a, b) => compareVersions(b.version, a.version));
  const total = inUse.reduce((n, v) => n + v.devices, 0);
  return json({ in_use: inUse, total, ...out });
}

async function setRole(request, env, me, id) {
  const b = await body(request);
  if (!ROLES.includes(b?.role)) return json({ error: 'bad role' }, 400);
  const them = await env.DB.prepare('SELECT * FROM accounts WHERE id = ?').bind(id).first();
  if (!them) return json({ error: 'not found' }, 404);
  if (me.role !== 'owner') {
    if (them.store !== me.store || them.role === 'owner' || b.role === 'owner') return json({ error: 'not allowed' }, 403);
  }
  if (them.id === me.id && me.role === 'owner' && b.role !== 'owner') {
    const owners = await env.DB.prepare("SELECT COUNT(*) AS n FROM accounts WHERE role = 'owner'").first();
    if ((owners?.n || 0) <= 1) return json({ error: "you're the only owner" }, 400);
  }
  await env.DB.prepare('UPDATE accounts SET role = ? WHERE id = ?').bind(b.role, id).run();
  return json({ ok: true });
}

/** A computer someone may change: their own, or (admins) one in their store, (the owner) any */
async function deviceFor(env, me, id) {
  const d = await env.DB.prepare('SELECT d.*, a.store, a.role FROM devices d JOIN accounts a ON a.id = d.account WHERE d.id = ?').bind(id).first();
  if (!d) return null;
  if (d.account === me.id) return d;
  if (me.role === 'owner') return d;
  if (me.role === 'admin' && d.store === me.store && d.role !== 'owner') return d;
  return null;
}

async function reportsFor(env, me) {
  const cols = `id, created_at, updated_at, kind, title, body, name, version, platform, screen, status, reply, fixed_in,
    store, ro, tag, vehicle, place`;
  const q = me.role === 'owner'
    ? env.DB.prepare(`SELECT ${cols} FROM reports ORDER BY created_at DESC LIMIT 1000`)
    : env.DB.prepare(`SELECT ${cols} FROM reports WHERE store = ? ORDER BY created_at DESC LIMIT 1000`).bind(me.store);
  const { results } = await q.all();
  return json({ reports: results || [], can_change: me.role === 'owner' });
}

export async function accounts(request, env, url) {
  const path = url.pathname.replace(/\/+$/, '');
  const m = request.method;

  if (path === '/v1/account/checkin' && m === 'POST') return checkin(request, env);
  if (path === '/v1/account/approve' && m === 'POST') return approve(request, env);
  if (path === '/v1/account/claim-owner' && m === 'POST') return claimOwner(request, env);
  if (path === '/v1/auth/start' && m === 'POST') return start(env);
  if (path === '/v1/auth/poll' && m === 'POST') return poll(request, env);

  const me = await sessionOf(request, env);
  if (path === '/v1/auth/logout' && m === 'POST') return logout(request, env, me);
  if (!me) return json({ error: 'signed out' }, 401);
  // (a change has to come from this site's own page: another site can't send this header without asking first)
  if (m !== 'GET' && request.headers.get('x-prodealer') !== '1') return json({ error: 'not allowed' }, 403);
  await env.DB.prepare('UPDATE sessions SET seen_at = ? WHERE token = ?').bind(Date.now(), me.session).run();

  if (path === '/v1/me' && m === 'GET') return meInfo(env, me);

  // a computer of your own (trusting a new one, forgetting an old one) is yours to change, whatever your role
  const dm = path.match(/^\/v1\/admin\/devices\/(\d+)$/);
  if (dm) {
    const d = await deviceFor(env, me, Number(dm[1]));
    if (!d) return json({ error: 'not found' }, 404);
    if (m === 'PATCH') {
      const b = await body(request);
      await env.DB.prepare('UPDATE devices SET trusted = ? WHERE id = ?').bind(b?.trusted ? 1 : 0, d.id).run();
      return json({ ok: true });
    }
    if (m === 'DELETE') {
      await env.DB.prepare('DELETE FROM devices WHERE id = ?').bind(d.id).run();
      return json({ ok: true });
    }
    return json({ error: 'method not allowed' }, 405);
  }

  if (me.role === 'tech') return json({ error: 'not allowed' }, 403);
  if (path === '/v1/admin/overview' && m === 'GET') return overview(env, me, url);
  if (path === '/v1/admin/reports' && m === 'GET') return reportsFor(env, me);
  const am = path.match(/^\/v1\/admin\/accounts\/([a-f0-9]{64})$/);
  if (am && m === 'PATCH') return setRole(request, env, me, am[1]);

  if (me.role !== 'owner') return json({ error: 'not allowed' }, 403);
  if (path === '/v1/admin/versions' && m === 'GET') return versions(env);
  return json({ error: 'not found' }, 404);
}

/** Whether a request is the owner's, signed in on the website (for the feedback routes in worker.js) */
export async function isOwnerSession(request, env) {
  const me = await sessionOf(request, env);
  if (!me || me.role !== 'owner') return false;
  if (request.method !== 'GET' && request.headers.get('x-prodealer') !== '1') return false;
  return true;
}