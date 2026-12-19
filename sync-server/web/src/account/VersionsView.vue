<script setup>
// The owner: what each update channel is giving out, which versions computers are actually on (seen in the last
// 30 days, across every store), and the releases still kept on the server
import { ref, computed, onMounted } from 'vue';
import Icon from '../components/Icon.vue';
import { api, channelLabel, compareVersions } from './api.js';

const data = ref(null);
const error = ref('');
onMounted(async () => {
  try {
    data.value = await api('/v1/admin/versions');
  } catch (e) {
    error.value = e.message;
  }
});
const stable = computed(() => data.value?.channels.find((c) => c.id === 'latest')?.version || '');
const pointedAt = (v) => (data.value?.channels || []).filter((c) => c.version === v).map((c) => c.name);
const onIt = (v) => (data.value?.in_use || []).filter((x) => x.version === v).reduce((n, x) => n + x.devices, 0);
const share = (n) => (data.value?.total ? Math.round((n / data.value.total) * 100) : 0);
</script>

<template>
  <div>
    <p v-if="error" class="err">{{ error }}</p>
    <div v-if="!data && !error" class="muted">Loading…</div>
    <template v-if="data">
      <div class="channels">
        <div v-for="(c, i) in data.channels" :key="c.id" class="tile" :style="{ '--d': `${i * 60}ms` }">
          <span class="l">{{ c.name }}</span>
          <span class="n">v{{ c.version }}</span>
          <span class="muted small">{{ onIt(c.version) }} computer{{ onIt(c.version) === 1 ? '' : 's' }} on it</span>
        </div>
      </div>

      <section class="card">
        <h3><Icon name="monitor" :size="18" /> What computers are running <span class="muted small">({{ data.total }} seen in the last 30 days)</span></h3>
        <div v-if="!data.in_use.length" class="muted">No computers have checked in yet.</div>
        <div v-for="(v, i) in data.in_use" :key="v.version + v.channel" class="vrow">
          <span class="vname">
            v{{ v.version }}
            <span class="muted small">{{ channelLabel(v.channel) }}</span>
            <span v-if="stable && compareVersions(v.version, stable) < 0" class="tag wait">behind</span>
          </span>
          <span class="vbar"><span :style="{ width: `${share(v.devices)}%`, '--i': i }" :class="{ old: stable && compareVersions(v.version, stable) < 0 }" /></span>
          <span class="vn">{{ share(v.devices) }}%</span>
          <span class="muted small who">{{ v.devices }} computers · {{ v.people }} people · {{ v.stores }} store{{ v.stores === 1 ? '' : 's' }}</span>
        </div>
      </section>

      <section class="card">
        <h3><Icon name="box" :size="18" /> Releases on the server</h3>
        <div class="kept">
          <span v-for="(v, i) in data.kept" :key="v" class="rel" :style="{ '--i': i }">
            v{{ v }}
            <span v-for="n in pointedAt(v)" :key="n" class="tag new">{{ n }}</span>
          </span>
        </div>
        <p v-if="!data.kept.length" class="muted">None yet.</p>
        <p class="muted small">Old releases are cleared every night, keeping the newest few and whatever a channel gives out.</p>
      </section>
    </template>
  </div>
</template>

<style scoped>
.muted { color: var(--muted); }
.small { font-size: 13px; }
.err { color: var(--bad); }
.card { background: var(--card); border-radius: 18px; box-shadow: var(--shadow); padding: 22px 24px; margin-bottom: 18px; }
h3 { display: flex; align-items: center; gap: 8px; margin: 0 0 16px; font-size: 16px; }
.channels { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 14px; margin-bottom: 18px; }
.tile {
  background: var(--card); border-radius: 16px; box-shadow: var(--shadow); padding: 18px 20px; display: flex; flex-direction: column; gap: 2px;
  animation: rise .6s var(--spring) var(--d) backwards;
}
.tile .l { color: var(--muted); font-size: 13px; font-weight: 700; text-transform: uppercase; letter-spacing: .05em; }
.tile .n { font-size: 28px; font-weight: 800; letter-spacing: -.02em; }
@keyframes rise { from { opacity: 0; transform: translateY(14px) scale(.97); } }
.vrow { display: grid; grid-template-columns: 230px 1fr 48px; gap: 4px 12px; align-items: center; margin-bottom: 12px; }
.vname { font-weight: 650; display: flex; gap: 8px; align-items: center; }
.vbar { height: 10px; border-radius: 99px; background: var(--soft); overflow: hidden; }
.vbar span {
  display: block; height: 100%; border-radius: 99px; background: var(--good);
  transform-origin: left; animation: grow-x .7s var(--spring) calc(var(--i) * 60ms) backwards;
}
.vbar span.old { background: var(--warn); }
@keyframes grow-x { from { transform: scaleX(0); } }
.vn { text-align: right; font-weight: 700; }
.who { grid-column: 2 / -1; margin-top: -4px; }
.kept { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 10px; }
.rel {
  display: inline-flex; gap: 6px; align-items: center; padding: 6px 12px; border-radius: 10px; background: var(--soft);
  font-weight: 650; font-size: 14px; animation: rise .5s var(--spring) calc(var(--i) * 30ms) backwards;
}
</style>