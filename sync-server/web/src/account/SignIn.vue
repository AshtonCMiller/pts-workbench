<script setup>
// Signing in with Workbench: the server gives a code, Workbench approves it (opened straight on it with the
// workbench:// link, or typed in Settings › Linked accounts), and this page asks every couple of seconds until it has.
import { ref, onMounted, onBeforeUnmount } from 'vue';
import Icon from '../components/Icon.vue';
import { api } from './api.js';

const emit = defineEmits(['signed-in']);
const code = ref('');
const state = ref('starting'); // starting → waiting → done | expired | error
const error = ref('');
let poll = '';
let timer = 0;
let expires = 0;
const left = ref('');

async function start() {
  clearInterval(timer);
  state.value = 'starting';
  try {
    const r = await api('/v1/auth/start', { method: 'POST' });
    code.value = r.code;
    poll = r.poll;
    expires = Date.now() + r.minutes * 60000;
    state.value = 'waiting';
    left.value = `${r.minutes}:00`;
    timer = setInterval(check, 2000);
  } catch (e) {
    error.value = e.message;
    state.value = 'error';
  }
}

async function check() {
  const s = Math.max(0, Math.round((expires - Date.now()) / 1000));
  left.value = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  if (s === 0) {
    clearInterval(timer);
    state.value = 'expired';
    return;
  }
  try {
    const r = await api('/v1/auth/poll', { method: 'POST', body: { poll } });
    if (r.done) {
      clearInterval(timer);
      state.value = 'done';
      setTimeout(() => emit('signed-in'), 700);
    }
  } catch (e) {
    if (/expired/.test(e.message)) {
      clearInterval(timer);
      state.value = 'expired';
    }
  }
}

const copied = ref(false);
async function copy() {
  try {
    await navigator.clipboard.writeText(code.value);
    copied.value = true;
    setTimeout(() => (copied.value = false), 1400);
  } catch { /* not allowed here */ }
}

onMounted(start);
onBeforeUnmount(() => clearInterval(timer));
</script>

<template>
  <div class="signin">
    <div class="card">
      <div class="badge" :class="state"><Icon :name="state === 'done' ? 'check' : 'lock'" :size="28" :stroke="2.2" /></div>
      <h1>Sign in with Workbench</h1>
      <p class="muted">No password: Workbench on your computer already knows it's you. Approve this code there.</p>

      <Transition name="fade" mode="out-in">
        <div v-if="state === 'waiting' || state === 'done'" key="code" class="code-box">
          <button class="code" :class="{ done: state === 'done' }" title="Copy" @click="copy">
            <span v-for="(c, i) in code" :key="i" :style="{ '--i': i }">{{ c }}</span>
          </button>
          <div class="muted small">{{ state === 'done' ? 'Approved. Signing you in…' : copied ? 'Copied' : `Waiting for Workbench · ${left}` }}</div>
          <a v-if="state === 'waiting'" class="btn" :href="`workbench://approve?code=${code}`">
            <Icon name="open" :size="17" /> Open Workbench to approve
          </a>
          <p v-if="state === 'waiting'" class="muted small how">
            Or in Workbench: <b>Settings › Linked accounts</b>, type the code and press <b>Sign in to prodealer.works</b>.
          </p>
        </div>
        <div v-else-if="state === 'expired'" key="expired" class="code-box">
          <p class="muted">That code ran out.</p>
          <button class="btn" @click="start"><Icon name="refresh" :size="16" /> Get a new code</button>
        </div>
        <div v-else-if="state === 'error'" key="error" class="code-box">
          <p class="muted">Couldn't start signing in ({{ error }}).</p>
          <button class="btn" @click="start"><Icon name="refresh" :size="16" /> Try again</button>
        </div>
        <div v-else key="starting" class="code-box"><span class="spinner" /></div>
      </Transition>
    </div>
    <p class="muted small foot">
      Don't have Workbench yet? <a href="/download/">Download it</a>: your account is made for you the first time it opens.
    </p>
  </div>
</template>

<style scoped>
.signin { max-width: 520px; margin: 40px auto 0; }
.card { background: var(--card); border-radius: 22px; box-shadow: var(--shadow); padding: 36px 32px; text-align: center; }
h1 { margin: 14px 0 6px; font-size: 26px; letter-spacing: -.02em; }
.muted { color: var(--muted); }
.small { font-size: 14px; }
.badge {
  width: 62px; height: 62px; border-radius: 20px; display: grid; place-items: center; margin: 0 auto;
  background: color-mix(in srgb, var(--accent) 14%, transparent); color: var(--accent);
  transition: background .4s, color .4s, transform .6s var(--spring);
}
.badge.done { background: color-mix(in srgb, var(--good) 16%, transparent); color: var(--good); transform: scale(1.1); }
.code-box { display: flex; flex-direction: column; align-items: center; gap: 12px; margin-top: 24px; min-height: 120px; }
.code {
  display: flex; gap: 4px; border: 0; background: var(--soft); border-radius: 16px; padding: 14px 18px; cursor: copy;
  font: 800 34px/1 ui-monospace, "Cascadia Mono", Consolas, monospace; color: var(--ink); letter-spacing: .02em;
  transition: transform .4s var(--spring), background .3s;
}
.code:hover { transform: scale(1.03); }
.code span { display: inline-block; animation: pop .6s var(--spring) calc(var(--i) * 45ms) backwards; }
.code span:nth-child(5) { color: var(--muted); }
.code.done { background: color-mix(in srgb, var(--good) 14%, transparent); }
@keyframes pop { from { opacity: 0; transform: translateY(12px) scale(.7); } }
.how { max-width: 26em; margin: 0; }
.foot { text-align: center; margin-top: 18px; }
.spinner {
  width: 28px; height: 28px; border-radius: 50%; border: 3px solid var(--line); border-top-color: var(--accent);
  animation: spin .8s linear infinite; margin-top: 30px;
}
@keyframes spin { to { transform: rotate(360deg); } }
.fade-enter-active { transition: opacity .3s, transform .45s var(--spring); }
.fade-leave-active { transition: opacity .15s; }
.fade-enter-from { opacity: 0; transform: translateY(10px); }
.fade-leave-to { opacity: 0; }
</style>