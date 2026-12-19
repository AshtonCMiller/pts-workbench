-- One row per person: an opaque ID and an encrypted, versioned blob. Nothing readable is stored.
CREATE TABLE IF NOT EXISTS stores (
  id TEXT PRIMARY KEY,          -- hash; can't be turned back into who it belongs to without guessing
  version INTEGER NOT NULL,     -- goes up by one on every save; used to catch two computers saving at once
  data TEXT NOT NULL,           -- encrypted on the computer before it is sent
  updated_at INTEGER NOT NULL
);

-- Bug reports and feature ideas sent from the app ("Feedback"). Readable on purpose (it's the point),
-- so the app sends no VINs or customer details with them: the person's name, what they wrote, the app
-- version, which screen they were on, and for a bug the RO, tag, year / make / model and the exact page
-- (so it can be opened there). Columns added later (account … place) are added by the deploy workflow.
CREATE TABLE IF NOT EXISTS reports (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  kind TEXT NOT NULL,             -- 'bug' or 'feature'
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  name TEXT NOT NULL DEFAULT '',  -- who sent it (as shown in the app)
  reporter TEXT NOT NULL,         -- random ID of the computer that sent it, so people can see their own
  version TEXT NOT NULL DEFAULT '',
  platform TEXT NOT NULL DEFAULT '',
  screen TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'new',  -- new · planned · in-progress · done · wont-do
  reply TEXT NOT NULL DEFAULT '',      -- a note back to the person, shown in their list
  fixed_in TEXT NOT NULL DEFAULT ''    -- the version it was fixed in ("0.5.0"), set when it's marked done
);
CREATE INDEX IF NOT EXISTS reports_reporter ON reports (reporter, created_at);
-- Phones that get notifications (the page at /phone/, added to the home screen). One row per phone.
CREATE TABLE IF NOT EXISTS push_subs (
  endpoint TEXT PRIMARY KEY,      -- where Apple's / Google's push service takes notifications for that phone
  pid TEXT NOT NULL,              -- whose phone: a hash of their sync ID
  token TEXT NOT NULL,            -- a hash of their send token (the token itself is never kept)
  p256dh TEXT NOT NULL,           -- the phone's public key and secret, to encrypt notifications for it
  auth TEXT NOT NULL,
  name TEXT NOT NULL DEFAULT '',  -- "iPhone", "Android phone"
  created_at INTEGER NOT NULL,
  seen_at INTEGER NOT NULL        -- the last time the page was opened on it
);
CREATE INDEX IF NOT EXISTS push_subs_pid ON push_subs (pid);

-- The server's own settings: its push signing key (made the first time it's needed)
CREATE TABLE IF NOT EXISTS config (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- ProDealer accounts (src/accounts.js): one per person (their store and employee number), made by the app.
CREATE TABLE IF NOT EXISTS accounts (
  id TEXT PRIMARY KEY,            -- SHA-256 of "account|<store>|<employee number>"
  store TEXT NOT NULL,            -- Xtime store ID
  dealer TEXT NOT NULL DEFAULT '',-- Ford P&A code
  emp TEXT NOT NULL,              -- employee number
  name TEXT NOT NULL DEFAULT '',
  role TEXT NOT NULL DEFAULT 'tech',   -- owner · admin · tech
  share_hours INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  seen_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS accounts_store ON accounts (store);
-- Each computer (each Workbench profile on it) that checks in for an account
CREATE TABLE IF NOT EXISTS devices (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  token TEXT NOT NULL UNIQUE,     -- SHA-256 of the computer's secret (the secret stays in its keyring)
  account TEXT NOT NULL,
  computer TEXT NOT NULL DEFAULT '',
  version TEXT NOT NULL DEFAULT '',
  channel TEXT NOT NULL DEFAULT '',
  platform TEXT NOT NULL DEFAULT '',
  trusted INTEGER NOT NULL DEFAULT 1,  -- may sign people in to the website
  created_at INTEGER NOT NULL,
  seen_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS devices_account ON devices (account);
-- Which days each account used the app (the dealership's day)
CREATE TABLE IF NOT EXISTS activity (
  account TEXT NOT NULL,
  day TEXT NOT NULL,
  PRIMARY KEY (account, day)
);
-- Flagged hours, for the store's admins (this pay period and the last): sent with every check-in
CREATE TABLE IF NOT EXISTS hours_shared (
  account TEXT NOT NULL,
  period_start INTEGER NOT NULL,
  period_end INTEGER NOT NULL,
  flagged REAL NOT NULL,
  ros INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (account, period_start)
);
-- Website sign-ins waiting for the app to approve them (10 minutes)
CREATE TABLE IF NOT EXISTS sign_ins (
  code TEXT PRIMARY KEY,          -- "K7QM-4XPA", shown on the website
  poll TEXT NOT NULL,             -- SHA-256 of the website's secret it asks with
  account TEXT,                   -- set when the app approves it
  created_at INTEGER NOT NULL,
  approved_at INTEGER
);
-- Signed in on the website (30 days)
CREATE TABLE IF NOT EXISTS sessions (
  token TEXT PRIMARY KEY,         -- SHA-256 of the cookie
  account TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  seen_at INTEGER,
  agent TEXT NOT NULL DEFAULT ''
);