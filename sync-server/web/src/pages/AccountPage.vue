<script setup>
// /account/: signs you in with Workbench (SignIn), then your account; a store admin also gets their store and its
// feedback, the owner every store, all the feedback and which versions are out
import { ref, computed, onMounted, watch, nextTick } from 'vue';
import TopBar from '../components/TopBar.vue';
import SiteFooter from '../components/SiteFooter.vue';
import Icon from '../components/Icon.vue';
import SignIn from '../account/SignIn.vue';
import MyAccount from '../account/MyAccount.vue';
import StoreView from '../account/StoreView.vue';
import FeedbackView from '../account/FeedbackView.vue';
import VersionsView from '../account/VersionsView.vue';
import { api, SignedOut, roleLabel } from '../account/api.js';

const state = ref('loading'); // loading → out | in | error
const me = ref(null); // { account, devices }
const error = ref('');

const role = computed(() => me.value?.account.role || 'tech');
const tabs = computed(() => {
  const t = [];
  if (role.value !== 'tech') t.push({ id: 'store', label: 'Store', icon: 'users' });
  if (role.value !== 'tech') t.push({ id: 'feedback', label: 'Feedback', icon: 'bug' });
  if (role.value === 'owner') t.push({ id: 'versions', label: 'Versions', icon: 'box' });
  t.push({ id: 'me', label: 'My account', icon: 'user' });
  return t;
});
const tab = ref(location.hash.slice(1) || '');
watch(tab, (t) => history.replaceState(null, '', `#${t}`));

async function load() {
  try {
    me.value = await api('/v1/me');
    state.value = 'in';
    if (!tabs.value.some((t) => t.id === tab.value)) tab.value = tabs.value[0].id;
  } catch (e) {
    if (e instanceof SignedOut) state.value = 'out';
    else {
      error.value = e.message;
      state.value = 'error';
    }
  }
}
async function signOut() {
  await api('/v1/auth/logout', { method: 'POST' }).catch(() => {});
  me.value = null;
  state.value = 'out';
}
onMounted(load);

// the highlight slides under the tab picked
const bar = ref(null);
const pill = ref({ left: 0, width: 0, ready: false });
async function place() {
  await nextTick();
  const el = bar.value?.querySelector(`[data-tab="${tab.value}"]`);
  if (!el) return;
  pill.value = { left: el.offsetLeft, width: el.offsetWidth, ready: pill.value.ready || pill.value.width > 0 };
  requestAnimationFrame(() => (pill.value.ready = true));
}
watch([tab, state, tabs], place);
onMounted(() => window.addEventListener('resize', place));
</script>

<template>
  <TopBar />
  <main class="wrap">
    <Transition name="swap" mode="out-in">
      <div v-if="state === 'loading'" key="loading" class="loading"><span class="spinner" /></div>

      <SignIn v-else-if="state === 'out'" key="out" @signed-in="load" />

      <div v-else-if="state === 'error'" key="error" class="card problem">
        <h2>Couldn't load your account</h2>
        <p class="muted">{{ error }}</p>
        <button class="btn" @click="load"><Icon name="refresh" :size="16" /> Try again</button>
      </div>

      <div v-else key="in" class="dash">
        <header class="who">
          <div class="avatar">{{ (me.account.name || '?').split(/\s+/).map((w) => w[0]).join('').slice(0, 2).toUpperCase() }}</div>
          <div>
            <h1>{{ me.account.name || `Employee ${me.account.emp}` }}</h1>
            <div class="muted">
              <span class="tag" :class="role === 'tech' ? 'ok' : 'new'">{{ roleLabel(role) }}</span>
              Store {{ me.account.store }}<template v-if="me.account.dealer"> · P&amp;A {{ me.account.dealer }}</template>
            </div>
          </div>
          <button class="btn ghost small out" @click="signOut"><Icon name="out" :size="16" /> Sign out</button>
        </header>

        <nav ref="bar" class="tabs">
          <span class="pill" :class="{ ready: pill.ready }" :style="{ transform: `translateX(${pill.left}px)`, width: `${pill.width}px` }" />
          <button v-for="t in tabs" :key="t.id" :data-tab="t.id" :class="{ on: tab === t.id }" @click="tab = t.id">
            <Icon :name="t.icon" :size="16" /> {{ t.label }}
          </button>
        </nav>

        <Transition name="page" mode="out-in">
          <StoreView v-if="tab === 'store'" key="store" :me="me.account" />
          <FeedbackView v-else-if="tab === 'feedback'" key="feedback" :me="me.account" />
          <VersionsView v-else-if="tab === 'versions'" key="versions" />
          <MyAccount v-else key="me" :me="me" @changed="load" />
        </Transition>
      </div>
    </Transition>
  </main>
  <SiteFooter />
</template>

<style scoped>
main { min-height: 70vh; padding-top: 28px; padding-bottom: 40px; }
.muted { color: var(--muted); }
.loading { display: grid; place-items: center; min-height: 50vh; }
.spinner {
  width: 34px; height: 34px; border-radius: 50%; border: 3px solid var(--line); border-top-color: var(--accent);
  animation: spin .8s linear infinite;
}
@keyframes spin { to { transform: rotate(360deg); } }
.card { background: var(--card); border-radius: 18px; box-shadow: var(--shadow); padding: 28px; }
.problem { max-width: 520px; margin: 60px auto; text-align: center; }

.who { display: flex; align-items: center; gap: 16px; margin-bottom: 22px; }
.who h1 { margin: 0; font-size: 26px; letter-spacing: -.02em; }
.who .muted { display: flex; gap: 10px; align-items: center; font-size: 14px; margin-top: 2px; }
.avatar {
  width: 52px; height: 52px; border-radius: 16px; display: grid; place-items: center; flex: none;
  background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #fff; font-weight: 800; font-size: 19px;
}
.out { margin-left: auto; }

.tabs {
  position: relative; display: inline-flex; gap: 4px; padding: 4px; border-radius: 14px;
  background: var(--soft); margin-bottom: 22px; max-width: 100%; overflow-x: auto;
}
.tabs button {
  position: relative; z-index: 1; display: inline-flex; align-items: center; gap: 7px; white-space: nowrap;
  border: 0; background: none; font: inherit; font-weight: 650; font-size: 14.5px; color: var(--muted);
  padding: 8px 14px; border-radius: 10px; cursor: pointer; transition: color .25s;
}
.tabs button.on { color: var(--ink); }
.pill {
  position: absolute; top: 4px; bottom: 4px; left: 0; border-radius: 10px; background: var(--card);
  box-shadow: 0 1px 2px rgba(15, 26, 43, .08), 0 4px 14px rgba(15, 26, 43, .08);
}
.pill.ready { transition: transform .5s var(--spring), width .5s var(--spring); }

.swap-enter-active, .page-enter-active { transition: opacity .35s var(--ease), transform .5s var(--spring); }
.swap-leave-active, .page-leave-active { transition: opacity .18s var(--ease), transform .18s var(--ease); }
.swap-enter-from { opacity: 0; transform: translateY(18px) scale(.98); }
.swap-leave-to { opacity: 0; transform: translateY(-8px); }
.page-enter-from { opacity: 0; transform: translateX(22px); }
.page-leave-to { opacity: 0; transform: translateX(-14px); }
</style>