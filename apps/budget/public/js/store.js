// Shared state of the page: who is signed in, toasts, and the reference data
// (categories, currencies) every page uses. `store.version` goes up after any change, and
// pages that load data watch it to reload.
import { reactive, computed, watch } from 'vue';
import { api } from './api.js';

export const store = reactive({
  user: undefined, // undefined = loading, null = no access
  error: null, // e.g. Purse is turned off for this account
  config: { version: '' },
  version: 0,
  categories: [],
  currencies: [],
  txModal: null, // null | { transaction, defaults }
  toasts: [],
});

/* ───────────── Account ───────────── */
export async function loadUser() {
  try {
    store.user = (await api.get('/auth/me')).user;
  } catch (e) {
    if (e.status !== 401) store.error = e.message; // 401 already went to the sign-in page
    store.user = null;
  }
}

export const loadConfig = () => api.get('/config').then((c) => (store.config = c)).catch(() => {});

// signing out is in the shared account menu (hub/account.js)

/* ───────────── Reference data ───────────── */
export const loadCategories = () => api.get('/categories').then((d) => (store.categories = d.categories));
export const loadCurrencies = () => api.get('/currencies').then((d) => (store.currencies = d.currencies));

/** Something changed: every page reloads what it shows */
export function bump() {
  store.version++;
  loadCategories().catch(() => {});
}

export const openTransaction = (transaction = null, defaults = {}) => (store.txModal = { transaction, defaults });
export const closeTransaction = () => (store.txModal = null);

/** Concrete colors for the charts (SVG attributes need real values) */
export const chartTheme = computed(() => ({ grid: '#222632', axis: '#868d9c', text: '#f2f4f8', muted: '#2c313d', surface: '#13161d', spend: '#3987e5', income: '#199e70', prev: '#606776' }));

/* ───────────── Toasts ───────────── */
function push(message, type) {
  const id = Math.random().toString(36).slice(2);
  store.toasts.push({ id, message, type });
  setTimeout(() => dismissToast(id), 4000);
}
export const dismissToast = (id) => (store.toasts = store.toasts.filter((t) => t.id !== id));
export const toast = { success: (m) => push(m, 'success'), error: (m) => push(m, 'error') };

/**
 * Loads `url()` now and whenever it or the data version changes. Returns a reactive
 * { data, loading, error }; a slower older answer never replaces a newer one.
 */
export function useApi(url) {
  const state = reactive({ data: null, loading: true, error: null });
  let seq = 0;
  watch(
    [url, () => store.version],
    async ([u]) => {
      if (!u) return;
      const mine = ++seq;
      state.loading = true;
      try {
        const data = await api.get(u);
        if (mine === seq) Object.assign(state, { data, loading: false, error: null });
      } catch (error) {
        if (mine === seq) Object.assign(state, { loading: false, error });
      }
    },
    { immediate: true },
  );
  return state;
}
