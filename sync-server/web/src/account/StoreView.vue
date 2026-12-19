<script setup>
// A store at a glance (store admins: theirs; the owner: any, picked from every store): who uses Workbench and when,
// the versions on its computers, roles, and everyone's flagged hours
import { ref, computed, onMounted } from 'vue';
import Icon from '../components/Icon.vue';
import { api, ago, roleLabel, channelLabel, compareVersions, newestStable, period } from './api.js';

const props = defineProps({ me: { type: Object, required: true } });
const data = ref(null);
const error = ref('');
const store = ref('');
const newest = ref('');
const open = ref(new Set());
const busy = ref('');

async function load() {
  error.value = '';
  try {
    data.value = await api(`/v1/admin/overview${store.value ? `?store=${encodeURIComponent(store.value)}` : ''}`);
    store.value = data.value.store;
  } catch (e) {
    error.value = e.message;
  }
}
onMounted(async () => {
  await load();
  newest.value = await newestStable();
});

const DAY = 86400000;
const people = computed(() => data.value?.people || []);
const activeToday = computed(() => people.value.filter((p) => Date.now() - p.seen_at < DAY).length);
const active7 = computed(() => people.value.filter((p) => Date.now() - p.seen_at < 7 * DAY).length);
const computers = computed(() => people.value.flatMap((p) => p.devices).filter((d) => Date.now() - d.seen_at < 30 * DAY));
const behind = computed(() => (newest.value ? computers.value.filter((d) => compareVersions(d.version, newest.value) < 0).length : 0));

// the last 30 days' active people, as bars
const days = computed(() => {
  const counts = new Map((data.value?.activity || []).map((a) => [a.day, a.n]));
  const out = [];
  for (let i = 29; i >= 0; i--) {
    const d = new Date(Date.now() - i * DAY);
    const key = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Chicago' }).format(d);
    out.push({ key, n: counts.get(key) || 0, label: d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' }), weekend: [0, 6].includes(d.getDay()) });
  }
  return out;
});
const peak = computed(() => Math.max(1, ...days.value.map((d) => d.n)));
const versionMax = computed(() => Math.max(1, ...(data.value?.versions || []).map((v) => v.devices)));

const canSetRole = (p) => props.me.role === 'owner' || (p.role !== 'owner' && p.id !== props.me.id);
const roles = computed(() => (props.me.role === 'owner' ? ['tech', 'admin', 'owner'] : ['tech', 'admin']));

async function setRole(p, role) {
  busy.value = p.id;
  try {
    await api(`/v1/admin/accounts/${p.id}`, { method: 'PATCH', body: { role } });
    p.role = role;
  } catch (e) {
    error.value = e.message;
  } finally {
    busy.value = '';
  }
}
async function trust(d) {
  busy.value = `d${d.id}`;
  try {
    await api(`/v1/admin/devices/${d.id}`, { method: 'PATCH', body: { trusted: true } });
    d.trusted = true;
  } catch (e) {
    error.value = e.message;
  } finally {
    busy.value = '';
  }
}
function toggle(id) {
  const s = new Set(open.value);
  s.has(id) ? s.delete(id) : s.add(id);
  open.value = s;
}
const newestOf = (p) => p.devices.reduce((v, d) => (!v || compareVersions(d.version, v) > 0 ? d.version : v), '');
</script>

<template>
  <div>
    <div v-if="data?.stores?.length > 1" class="stores">
      <span class="muted small">Store</span>
      <button v-for="s in data.stores" :key="s.store" class="chip" :class="{ on: s.store === store }" @click="store = s.store; load()">
        {{ s.store }}<template v-if="s.dealer"> · {{ s.dealer }}</template> <span class="muted">{{ s.people }}</span>
      </button>
    </div>

    <p v-if="error" class="err">{{ error }}</p>
    <div v-if="!data && !error" class="muted">Loading the store…</div>

    <template v-if="data">
      <div class="tiles">
        <div class="tile" style="--d: 0ms"><span class="n">{{ people.length }}</span><span class="l">People with Workbench</span></div>
        <div class="tile" style="--d: 60ms"><span class="n">{{ activeToday }}</span><span class="l">Used it today</span></div>
        <div class="tile" style="--d: 120ms"><span class="n">{{ active7 }}</span><span class="l">This week</span></div>
        <div class="tile" :class="{ warn: behind }" style="--d: 180ms">
          <span class="n">{{ behind }}</span><span class="l">Computers behind {{ newest ? `v${newest}` : 'the newest' }}</span>
        </div>
      </div>

      <div class="two">
        <section class="card">
          <h3><Icon name="chart" :size="18" /> People using Workbench, last 30 days</h3>
          <div class="bars">
            <div v-for="(d, i) in days" :key="d.key" class="bar" :class="{ weekend: d.weekend }" :title="`${d.label}: ${d.n}`">
              <span :style="{ height: `${(d.n / peak) * 100}%`, '--i': i }" />
            </div>
          </div>
          <div class="axis muted small"><span>{{ days[0].label }}</span><span>Today</span></div>
        </section>
        <section class="card">
          <h3><Icon name="box" :size="18" /> Versions on this store's computers</h3>
          <div v-if="!data.versions.length" class="muted">No computers seen in the last 30 days.</div>
          <div v-for="(v, i) in data.versions" :key="v.version + v.channel" class="vrow">
            <span class="vname">v{{ v.version }} <span class="muted small">{{ channelLabel(v.channel) }}</span></span>
            <span class="vbar"><span :style="{ width: `${(v.devices / versionMax) * 100}%`, '--i': i }" :class="{ old: newest && compareVersions(v.version, newest) < 0 }" /></span>
            <span class="vn">{{ v.devices }}</span>
          </div>
        </section>
      </div>

      <section class="card">
        <h3><Icon name="users" :size="18" /> People</h3>
        <div class="table">
          <div class="tr th">
            <span>Name</span><span>Role</span><span>Workbench</span><span>Last used</span><span>Flagged hours</span><span />
          </div>
          <template v-for="p in people" :key="p.id">
            <div class="tr" :class="{ open: open.has(p.id) }" @click="toggle(p.id)">
              <span><b>{{ p.name || '—' }}</b> <span class="muted small">#{{ p.emp }}</span></span>
              <span @click.stop>
                <select v-if="canSetRole(p)" :value="p.role" :disabled="busy === p.id" @change="setRole(p, $event.target.value)">
                  <option v-for="r in roles" :key="r" :value="r">{{ roleLabel(r) }}</option>
                </select>
                <span v-else>{{ roleLabel(p.role) }}</span>
              </span>
              <span>
                <template v-if="p.devices.length">
                  v{{ newestOf(p) }}
                  <span v-if="newest && compareVersions(newestOf(p), newest) < 0" class="tag wait">behind</span>
                </template>
                <span v-else class="muted">—</span>
              </span>
              <span class="muted">{{ ago(p.seen_at) }}</span>
              <span>
                <template v-if="p.hours?.length">
                  <b>{{ p.hours[0].flagged.toFixed(1) }} h</b>
                  <span class="muted small"> {{ period(p.hours[0].start, p.hours[0].end) }}</span>
                  <span v-if="p.hours[1]" class="muted small"> · last {{ p.hours[1].flagged.toFixed(1) }} h</span>
                </template>
                <span v-else class="muted small">not sent yet</span>
              </span>
              <span class="chev"><Icon name="chev" :size="14" /></span>
            </div>
            <Transition name="drop">
              <div v-if="open.has(p.id)" class="devices">
                <div v-for="d in p.devices" :key="d.id" class="dev">
                  <Icon name="monitor" :size="16" />
                  <b>{{ d.computer || 'A computer' }}</b>
                  <span class="muted small">v{{ d.version }} · {{ channelLabel(d.channel) }} · {{ d.platform }} · seen {{ ago(d.seen_at) }}</span>
                  <span v-if="!d.trusted" class="tag wait">Waiting to be trusted</span>
                  <button v-if="!d.trusted" class="btn small" :disabled="busy === `d${d.id}`" @click.stop="trust(d)">Trust it</button>
                </div>
                <div v-if="!p.devices.length" class="muted small">No computers.</div>
              </div>
            </Transition>
          </template>
        </div>
      </section>
    </template>
  </div>
</template>

<style scoped>
.card { background: var(--card); border-radius: 18px; box-shadow: var(--shadow); padding: 22px 24px; margin-bottom: 18px; }
h3 { display: flex; align-items: center; gap: 8px; margin: 0 0 16px; font-size: 16px; }
.muted { color: var(--muted); }
.small { font-size: 13px; }
.err { color: var(--bad); }
.stores { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 16px; }
.chip {
  border: 0; font: inherit; font-size: 14px; font-weight: 600; padding: 6px 12px; border-radius: 99px; cursor: pointer;
  background: var(--soft); color: var(--ink); transition: background .25s, color .25s, transform .35s var(--spring);
}
.chip:hover { transform: translateY(-1px); }
.chip.on { background: var(--accent); color: var(--accent-ink); }
.chip.on .muted { color: inherit; opacity: .8; }

.tiles { display: grid; grid-template-columns: repeat(auto-fit, minmax(190px, 1fr)); gap: 14px; margin-bottom: 18px; }
.tile {
  background: var(--card); border-radius: 16px; box-shadow: var(--shadow); padding: 18px 20px; display: flex; flex-direction: column;
  animation: rise .6s var(--spring) var(--d) backwards;
}
.tile .n { font-size: 32px; font-weight: 800; letter-spacing: -.03em; }
.tile .l { color: var(--muted); font-size: 14px; }
.tile.warn .n { color: var(--warn); }
@keyframes rise { from { opacity: 0; transform: translateY(14px) scale(.97); } }

.two { display: grid; grid-template-columns: repeat(auto-fit, minmax(340px, 1fr)); gap: 18px; }
.bars { display: flex; align-items: flex-end; gap: 3px; height: 130px; }
.bar { flex: 1; height: 100%; display: flex; align-items: flex-end; border-radius: 4px; }
.bar span {
  width: 100%; min-height: 3px; border-radius: 4px; background: linear-gradient(to top, var(--accent), var(--accent-2));
  transform-origin: bottom; animation: grow .7s var(--spring) calc(var(--i) * 14ms) backwards;
}
.bar.weekend span { opacity: .55; }
@keyframes grow { from { transform: scaleY(0); } }
.axis { display: flex; justify-content: space-between; margin-top: 6px; }
.vrow { display: grid; grid-template-columns: 170px 1fr 32px; gap: 10px; align-items: center; margin-bottom: 9px; }
.vname { font-weight: 650; white-space: nowrap; }
.vbar { height: 10px; border-radius: 99px; background: var(--soft); overflow: hidden; }
.vbar span {
  display: block; height: 100%; border-radius: 99px; background: var(--good);
  transform-origin: left; animation: grow-x .7s var(--spring) calc(var(--i) * 60ms) backwards;
}
.vbar span.old { background: var(--warn); }
@keyframes grow-x { from { transform: scaleX(0); } }
.vn { text-align: right; font-weight: 700; }

.table { display: flex; flex-direction: column; }
.tr {
  display: grid; grid-template-columns: 1.5fr 1fr 1fr .8fr 1.5fr 24px; gap: 12px; align-items: center;
  padding: 11px 10px; border-radius: 10px; cursor: pointer; transition: background .2s;
}
.tr:not(.th):hover, .tr.open { background: var(--soft); }
.th { cursor: default; color: var(--muted); font-size: 12.5px; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; }
.chev { color: var(--muted); transition: transform .4s var(--spring); }
.tr.open .chev { transform: rotate(90deg); }
select { font: inherit; font-size: 14px; padding: 5px 8px; border-radius: 8px; border: 1px solid var(--line); background: var(--card); color: var(--ink); }
.devices { padding: 4px 10px 12px 26px; display: flex; flex-direction: column; gap: 6px; overflow: hidden; }
.dev { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.drop-enter-active { transition: opacity .3s, transform .45s var(--spring); }
.drop-leave-active { transition: opacity .15s; }
.drop-enter-from { opacity: 0; transform: translateY(-8px); }
.drop-leave-to { opacity: 0; }
@media (max-width: 760px) {
  .tr { grid-template-columns: 1fr 1fr; }
  .th { display: none; }
}
</style>