// The account pages (/account/): sign in with Workbench, then your account, and for admins their store's people,
// versions and feedback (the owner: every store, and what's out)
import { createApp } from 'vue';
import AccountPage from './pages/AccountPage.vue';
import './styles.css';

createApp(AccountPage).mount('#app');