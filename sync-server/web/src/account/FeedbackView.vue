<script setup>
// Feedback from the app: bug reports and ideas (the owner: everyone's, and can answer; a store admin: their store's).
// A bug opens in Workbench on its RO and the page it happened on.
import { ref, computed, onMounted } from 'vue';
import Icon from '../components/Icon.vue';
import { api, ago, openLink, placeLabel } from './api.js';

defineProps({ me: { type: Object, required: true } });
const list = ref([]);
const canChange = ref(false);
const error = ref('');
const loaded = ref(false);
const filter = ref('open');
const picked = ref(null);
const draft = ref({ status: 'new', reply: '', fixed_in: '' });
const saving = ref(false);
const saved = ref('');

const STATUSES = [
  ['new', 'New'], ['planned', 'Planned'], ['in-progress', 'Working on it'], ['done', 'Done'], ['wont-do', "Won't do"],
];
const statusLabel = (s) => (STATUSES.find(([k]) => k === s) || [s, s])[1];
const FILTERS = [['open', 'Open'], ['new', 'New'], ['bug', 'Bugs'], ['feature', 'Ideas'], ['all', 'Everything']];

const shown = computed(() => list.value.filter((r) => {
  const open = !['done', 'wont-do'].includes(r.status);
  return filter.value === 'all' || (filter.value === 'open' && open) || (filter.value === 'new' && r.status === 'new')
    || (filter.value === r.kind && open);
}));
const count = (f) => list.value.filter((r) => {
  const open = !['done', 'wont-do'].includes(r.status);
  return f === 'all' || (f === 'open' && open) || (f === 'new' && r.status === 'new') || (f === r.kind && open);
}).length;

async function load() {
  try {
    const r = await api('/v1/admin/reports');
    list.value = r.reports;
    canChange.value = r.can_change;
  } catch (e) {
    error.value = e.message;
  }
  loaded.value = true;
}
onMounted(load);

function pick(r) {
  picked.value = r;
  draft.value = { status: r.status, reply: r.reply || '', fixed_in: r.fixed_in || '' };
  saved.value = '';
}

async function save() {
  const r = picked.value;
  saving.value = true;
  try {
    await api(`/v1/reports/${r.id}`, { method: 'PATCH', body: draft.value });
    Object.assign(r, draft.value, { updated_at: Date.now() });
    saved.value = 'Saved';
    setTimeout(() => (saved.value = ''), 1600);
  } catch (e) {
    saved.value = e.message;
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div>
    <div class="filters">
      <button v-for="[k, label] in FILTERS" :key="k" class="chip" :class="{ on: filter === k }" @click="filter = k">
        {{ label }} <span class="n">{{ count(k) }}</span>
      </button>
    </div>
    <p v-if="error" class="err">{{ error }}</p>

    <div class="split">
      <TransitionGroup name="row" tag="div" class="list">
        <button v-for="r in shown" :key="r.id" class="item" :class="{ on: picked?.id === r.id }" @click="pick(r)">
          <span class="top">
            <span class="tag" :class="r.kind === 'bug' ? 'wait' : 'new'">{{ r.kind === 'bug' ? 'Bug' : 'Idea' }}</span>
            <span class="status" :class="r.status">{{ statusLabel(r.status) }}</span>
            <span class="muted small when">{{ ago(r.created_at) }}</span>
          </span>
          <b class="title">{{ r.title }}</b>
          <span class="muted small">{{ r.name || 'Someone' }} · v{{ r.version }}<template v-if="r.ro"> · RO {{ r.ro }}</template></span>
        </button>
        <div v-if="loaded && !shown.length" key="none" class="muted empty">Nothing here.</div>
      </TransitionGroup>

      <Transition name="page" mode="out-in">
        <section v-if="picked" :key="picked.id" class="card detail">
          <div class="top">
            <span class="tag" :class="picked.kind === 'bug' ? 'wait' : 'new'">{{ picked.kind === 'bug' ? 'Bug' : 'Idea' }}</span>
            <span class="muted small">#{{ picked.id }} · {{ new Date(picked.created_at).toLocaleString() }}</span>
          </div>
          <h2>{{ picked.title }}</h2>
          <p class="body">{{ picked.body || '(nothing more written)' }}</p>

          <dl>
            <dt>From</dt><dd>{{ picked.name || '—' }}<template v-if="picked.store"> · store {{ picked.store }}</template></dd>
            <dt>Workbench</dt><dd>v{{ picked.version }} <span class="muted small">{{ picked.platform }}</span></dd>
            <dt>Page</dt><dd>{{ placeLabel(picked) || '—' }}</dd>
            <template v-if="picked.ro">
              <dt>RO</dt><dd>{{ picked.ro }}<template v-if="picked.tag"> · tag {{ picked.tag }}</template></dd>
              <dt>Vehicle</dt><dd>{{ picked.vehicle || '—' }}</dd>
            </template>
          </dl>

          <div v-if="picked.ro || picked.place" class="go">
            <a class="btn" :href="openLink(picked)"><Icon name="open" :size="17" /> Open in Workbench</a>
            <span class="muted small">
              Opens {{ picked.ro ? `RO ${picked.ro}` : 'the app' }} on that page. Workbench looks the RO up in your Xtime
              to find the vehicle (no VIN is ever sent with a report).
            </span>
          </div>

          <form v-if="canChange" class="answer" @submit.prevent="save">
            <label>Status
              <select v-model="draft.status">
                <option v-for="[k, label] in STATUSES" :key="k" :value="k">{{ label }}</option>
              </select>
            </label>
            <label v-if="draft.status === 'done'">Fixed in
              <input v-model="draft.fixed_in" placeholder="0.6.1">
            </label>
            <label class="wide">Reply (they see it in the app)
              <textarea v-model="draft.reply" rows="3" />
            </label>
            <div class="row">
              <button class="btn small" :disabled="saving">Save</button>
              <Transition name="fade"><span v-if="saved" class="muted small">{{ saved }}</span></Transition>
            </div>
          </form>
        </section>
        <section v-else key="none" class="card detail placeholder muted">
          <Icon name="bug" :size="30" /><span>Pick a report to see it.</span>
        </section>
      </Transition>
    </div>
  </div>
</template>

<style scoped>
.muted { color: var(--muted); }
.small { font-size: 13px; }
.err { color: var(--bad); }
.filters { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 16px; }
.chip {
  border: 0; font: inherit; font-size: 14px; font-weight: 600; padding: 6px 12px; border-radius: 99px; cursor: pointer;
  background: var(--soft); color: var(--ink); transition: background .25s, color .25s, transform .35s var(--spring);
}
.chip:hover { transform: translateY(-1px); }
.chip.on { background: var(--accent); color: var(--accent-ink); }
.chip .n { opacity: .65; margin-left: 2px; }
.split { display: grid; grid-template-columns: minmax(280px, 380px) 1fr; gap: 18px; align-items: start; }
@media (max-width: 860px) { .split { grid-template-columns: 1fr; } }
.list { display: flex; flex-direction: column; gap: 8px; max-height: 72vh; overflow-y: auto; padding: 2px; }
.item {
  text-align: left; border: 0; font: inherit; color: inherit; cursor: pointer; display: flex; flex-direction: column; gap: 4px;
  background: var(--card); border-radius: 14px; padding: 12px 14px; box-shadow: 0 1px 2px rgba(15, 26, 43, .06);
  transition: transform .35s var(--spring), box-shadow .25s;
}
.item:hover { transform: translateX(3px); }
.item.on { box-shadow: inset 0 0 0 2px var(--accent); }
.top { display: flex; align-items: center; gap: 8px; }
.when { margin-left: auto; }
.title { font-size: 15px; }
.status { font-size: 12px; font-weight: 700; color: var(--muted); }
.status.new { color: var(--accent); }
.status.done { color: var(--good); }
.empty { padding: 30px 0; text-align: center; }
.card { background: var(--card); border-radius: 18px; box-shadow: var(--shadow); padding: 22px 24px; }
.detail h2 { font-size: 22px; margin: 10px 0 8px; }
.body { white-space: pre-wrap; line-height: 1.55; }
.placeholder { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 60px 0; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 6px 18px; margin: 18px 0; }
dt { color: var(--muted); font-size: 14px; }
dd { margin: 0; font-weight: 600; }
.go { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; padding: 14px; border-radius: 14px; background: var(--soft); }
.go .muted { flex: 1; min-width: 220px; }
.answer { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; margin-top: 18px; padding-top: 18px; border-top: 1px solid var(--line); }
.answer label { display: flex; flex-direction: column; gap: 4px; font-size: 13px; font-weight: 650; color: var(--muted); }
.answer .wide, .answer .row { grid-column: 1 / -1; }
.row { display: flex; align-items: center; gap: 12px; }
select, input, textarea {
  font: inherit; font-size: 14.5px; color: var(--ink); background: var(--card); border: 1px solid var(--line);
  border-radius: 10px; padding: 8px 10px;
}
textarea { resize: vertical; }
.row-enter-active, .row-leave-active { transition: all .4s var(--spring); }
.row-enter-from, .row-leave-to { opacity: 0; transform: translateY(-8px); }
.page-enter-active { transition: opacity .3s, transform .45s var(--spring); }
.page-leave-active { transition: opacity .15s; }
.page-enter-from { opacity: 0; transform: translateX(16px); }
.page-leave-to { opacity: 0; }
.fade-enter-active, .fade-leave-active { transition: opacity .3s; }
.fade-enter-from, .fade-leave-to { opacity: 0; }
</style>