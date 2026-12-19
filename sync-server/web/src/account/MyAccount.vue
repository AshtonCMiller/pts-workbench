<script setup>
// Your account: who you are, your computers (trust a new one, forget an old one), and whether your hours are shared
import { ref } from 'vue';
import Icon from '../components/Icon.vue';
import { api, ago, channelLabel, roleLabel } from './api.js';

const props = defineProps({ me: { type: Object, required: true } });
const emit = defineEmits(['changed']);
const busy = ref('');
const error = ref('');

async function act(key, path, opts) {
  busy.value = key;
  error.value = '';
  try {
    await api(path, opts);
    emit('changed');
  } catch (e) {
    error.value = e.message;
  } finally {
    busy.value = '';
  }
}
const trust = (d, yes) => act(`t${d.id}`, `/v1/admin/devices/${d.id}`, { method: 'PATCH', body: { trusted: yes } });
const forget = (d) => act(`f${d.id}`, `/v1/admin/devices/${d.id}`, { method: 'DELETE' });
</script>

<template>
  <div class="grid">
    <section class="card">
      <h3><Icon name="user" :size="18" /> Account</h3>
      <dl>
        <dt>Name</dt><dd>{{ props.me.account.name || '—' }}</dd>
        <dt>Employee number</dt><dd>{{ props.me.account.emp }}</dd>
        <dt>Store</dt><dd>{{ props.me.account.store }}</dd>
        <dt>Role</dt><dd>{{ roleLabel(props.me.account.role) }}</dd>
        <dt>Since</dt><dd>{{ new Date(props.me.account.created_at).toLocaleDateString() }}</dd>
      </dl>
      <p class="muted small">Your name and numbers come from Workbench's settings; change them there.</p>
    </section>

    <section class="card">
      <h3><Icon name="clock" :size="18" /> Your hours</h3>
      <p>
        Your flagged hours for this pay period and the last go to your store's admins with each check-in from
        Workbench, so work can be handed out fairly. Nothing else from your hours, and no customer details.
      </p>
      <p class="muted small">{{ props.me.account.share_hours ? 'Up to date as of your last check-in.' : 'Not sent yet: they go the next time Workbench checks in.' }}</p>
    </section>

    <section class="card wide">
      <h3><Icon name="monitor" :size="18" /> Your computers</h3>
      <TransitionGroup name="row" tag="ul" class="devices">
        <li v-for="d in props.me.devices" :key="d.id">
          <div class="dev-main">
            <b>{{ d.computer || 'A computer' }}</b>
            <span class="muted small">v{{ d.version || '?' }} · {{ channelLabel(d.channel) }} · seen {{ ago(d.seen_at) }}</span>
          </div>
          <span v-if="!d.trusted" class="tag wait">Waiting to be trusted</span>
          <button v-if="!d.trusted" class="btn small" :disabled="busy === `t${d.id}`" @click="trust(d, true)">Trust it</button>
          <button class="btn ghost small" :disabled="busy === `f${d.id}`" @click="forget(d)">Forget</button>
        </li>
      </TransitionGroup>
      <p class="muted small">
        A computer that's trusted can sign you in here. New computers on a store admin's or the owner's account wait
        until they're trusted, so nobody gets admin rights just by typing your employee number.
      </p>
      <p v-if="error" class="err small">{{ error }}</p>
    </section>
  </div>
</template>

<style scoped>
.grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); gap: 18px; }
.card { background: var(--card); border-radius: 18px; box-shadow: var(--shadow); padding: 22px 24px; }
.wide { grid-column: 1 / -1; }
h3 { display: flex; align-items: center; gap: 8px; margin: 0 0 14px; font-size: 16px; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 8px 18px; margin: 0 0 12px; }
dt { color: var(--muted); font-size: 14px; }
dd { margin: 0; font-weight: 600; }
.muted { color: var(--muted); }
.small { font-size: 13.5px; }
.err { color: var(--bad); }
.devices { list-style: none; margin: 0 0 12px; padding: 0; display: flex; flex-direction: column; gap: 8px; }
.devices li { display: flex; align-items: center; gap: 10px; padding: 12px 14px; border-radius: 12px; background: var(--soft); }
.dev-main { display: flex; flex-direction: column; margin-right: auto; }
.row-enter-active, .row-leave-active { transition: all .4s var(--spring); }
.row-enter-from, .row-leave-to { opacity: 0; transform: translateX(-16px); }
button:disabled { opacity: .6; cursor: default; }
</style>