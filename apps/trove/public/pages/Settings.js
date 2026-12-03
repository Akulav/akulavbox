import { ref, reactive, onMounted } from 'vue';
import Icon from '../components/Icon.js';
import { BrandMark, MadeBy } from '../components/Brand.js';
import { api, account, refreshAccount, parseDbDate, storage, app } from '../lib/api.js';
import { toast, attempt } from '../lib/ui.js';

// Trove settings (#/settings): what only Trove has. The account itself (picture, username, password,
// sign-ins, theme) is AkulavBox's Profile, /profile.
export default {
  components: { Icon, BrandMark, MadeBy },
  template: /*html*/`
    <div class="max-w-3xl mx-auto">
      <h1 class="title text-[28px] md:text-[32px] leading-tight mb-6">Trove settings</h1>

      <div class="space-y-5 stagger">
      <a href="/profile" class="panel p-5 flex items-center gap-4 hover:border-accent/50 transition-colors">
        <span class="w-10 h-10 rounded-xl bg-accent/15 text-accent grid place-items-center shrink-0"><Icon name="user" :size="20" /></span>
        <div class="flex-1 min-w-0"><p class="font-semibold">Your AkulavBox profile</p><p class="text-xs text-muted">Picture, username, password, sign-ins, storage and theme, for every app.</p></div>
        <Icon name="chevron-right" :size="18" class="text-muted" />
      </a>

      <section id="link-downloads" class="panel p-5 md:p-6">
        <h2 class="title text-lg mb-1 flex items-center gap-2">Link downloads<span v-if="ck.saved" class="chip chip-ok">Cookies saved</span></h2>
        <p class="text-muted text-[13.5px] mb-4">Age-restricted, members-only or sign-in videos (YouTube “Sign in to confirm your age”, and sites that check your age) need your browser’s sign-in cookies.
          They’re stored encrypted, used only for your own downloads, and never shown again.</p>
        <div v-if="ck.saved" class="rounded-xl bg-elevated/60 px-4 py-3 mb-4 text-[13px]">
          <p class="font-medium mb-1">Signed in for {{ ck.sites.length }} site{{ ck.sites.length === 1 ? '' : 's' }}<span v-if="ck.updated_at" class="text-muted font-normal"> · saved {{ since(ck.updated_at) }}</span></p>
          <p class="text-muted break-words">{{ ck.sites.slice(0, 12).join(', ') }}<template v-if="ck.sites.length > 12">, +{{ ck.sites.length - 12 }} more</template></p>
        </div>
        <details class="mb-4 text-[13px]" :open="!ck.saved">
          <summary class="cursor-pointer font-medium">How to get a cookies.txt</summary>
          <ol class="list-decimal pl-5 mt-2 space-y-1 text-muted">
            <li>On your computer, sign in to the site (for YouTube, one account that has confirmed its age) in a normal browser window.</li>
            <li>Install an extension that exports cookies in “Netscape” format, such as <span class="text-fg">Get cookies.txt LOCALLY</span>.</li>
            <li>Open the site, export its cookies, then paste the text below or pick the file. Cookies expire after a while; export fresh ones if downloads start asking again.</li>
          </ol>
        </details>
        <textarea v-model="ck.text" rows="4" class="input !h-auto py-2 font-mono text-[12px]" placeholder="# Netscape HTTP Cookie File&#10;.youtube.com&#9;TRUE&#9;/&#9;TRUE&#9;…" spellcheck="false" autocomplete="off" aria-label="Cookies"></textarea>
        <input ref="cookieFile" type="file" accept=".txt,.json,text/plain,application/json" class="hidden" @change="onCookieFile">
        <div class="flex flex-wrap gap-2 mt-3">
          <button class="btn btn-primary btn-sm" :disabled="!ck.text.trim() || ck.busy" @click="saveCookies"><Icon :name="ck.busy ? 'loader' : 'check'" :size="15" />Save cookies</button>
          <button class="btn btn-sm" @click="cookieFile.click()"><Icon name="upload" :size="15" />Pick a file</button>
          <button v-if="ck.saved" class="btn btn-ghost btn-sm !text-danger" @click="removeCookies"><Icon name="trash" :size="15" />Remove</button>
        </div>
      </section>

      <section class="panel p-5 md:p-6">
        <h2 class="title text-lg mb-1">Sections</h2>
        <p class="text-muted text-[13.5px] mb-5">Saved to your account, so it applies on every device.</p>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="min-w-0 max-w-md"><p class="font-medium text-[14px]">XXX</p><p class="text-xs text-muted">A separate, private section for adult videos, with its own downloads and collections. While it’s off, the section, its folder and its files stay hidden everywhere.</p></div>
          <div class="seg" role="radiogroup" aria-label="XXX section">
            <button :class="{ on: account.show_xxx }" @click="setXxx(true)" role="radio" :aria-checked="!!account.show_xxx"><Icon name="flame" :size="14" />On</button>
            <button :class="{ on: !account.show_xxx }" @click="setXxx(false)" role="radio" :aria-checked="!account.show_xxx">Off</button>
          </div>
        </div>
      </section>

      <section class="panel p-5 md:p-6">
        <h2 class="title text-lg mb-1">Appearance</h2>
        <p class="text-muted text-[13.5px] mb-5">Saved in this browser. The theme is in your <a href="/profile" class="text-accent hover:underline">profile</a>.</p>
        <div class="space-y-5">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div><p class="font-medium text-[14px]">Background animation</p><p class="text-xs text-muted">Slowly drifting colours behind Trove. Turn it off to save battery.</p></div>
            <div class="seg" role="radiogroup" aria-label="Background animation">
              <button :class="{ on: motion === 'on' }" @click="setMotion('on')" role="radio" :aria-checked="motion === 'on'"><Icon name="sparkles" :size="14" />On</button>
              <button :class="{ on: motion === 'off' }" @click="setMotion('off')" role="radio" :aria-checked="motion === 'off'">Off</button>
            </div>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div><p class="font-medium text-[14px]">Keyboard shortcuts</p><p class="text-xs text-muted">Press <span class="kbd">?</span> anywhere to see them.</p></div>
          </div>
        </div>
      </section>

      <section class="panel p-5 md:p-6 flex items-center gap-4">
        <BrandMark :size="52" :animated="true" />
        <div class="flex-1 min-w-0">
          <p class="title text-lg brand-text">Trove</p>
          <p class="text-muted text-[13px]">Version {{ app.version || '…' }} · your files, photos, music, videos and books, part of AkulavBox.</p>
          <p class="text-[13px] mt-1"><a href="/connect" class="text-accent hover:underline">AI connectors</a> · <a href="/" class="text-accent hover:underline">All apps</a></p>
          <MadeBy class="mt-1.5" />
        </div>
      </section>
      </div>
    </div>
  `,
  setup() {
    const motion = ref(document.documentElement.dataset.motion || 'on');
    const setMotion = (m) => { motion.value = m; document.documentElement.dataset.motion = m; storage.write('akulavMotion', m === 'off' ? 'off' : null); };

    async function setXxx(on) {
      if (!!account.show_xxx === on) return;
      const r = await attempt(() => api('/api/user/settings', { method: 'PATCH', body: { show_xxx: on } }), on ? 'XXX section turned on' : 'XXX section turned off and hidden');
      if (r) account.show_xxx = r.show_xxx;
    }

    const since = (s) => { const d = parseDbDate(s); return d ? d.toLocaleDateString([], { year: 'numeric', month: 'long', day: 'numeric' }) : ''; };

    // ---------- sign-in cookies for link downloads ----------
    const ck = reactive({ saved: false, sites: [], updated_at: null, text: '', busy: false });
    const cookieFile = ref(null);
    const loadCookies = async () => { try { Object.assign(ck, await api('/api/downloads/cookies')); } catch (e) { /* downloads may be off */ } };
    async function saveCookies() {
      ck.busy = true;
      const r = await attempt(() => api('/api/downloads/cookies', { method: 'PUT', body: { text: ck.text } }), 'Cookies saved. Try the download again.');
      ck.busy = false;
      if (r) Object.assign(ck, r, { text: '' });
    }
    async function onCookieFile(e) {
      const f = e.target.files && e.target.files[0];
      e.target.value = '';
      if (!f) return;
      if (f.size > 1024 * 1024) return toast.error('That file is larger than 1 MB.');
      ck.text = await f.text();
      await saveCookies();
    }
    async function removeCookies() {
      await attempt(async () => { await api('/api/downloads/cookies', { method: 'DELETE' }); Object.assign(ck, { saved: false, sites: [], updated_at: null }); }, 'Cookies removed');
    }

    onMounted(() => {
      refreshAccount();
      loadCookies().then(() => { if (location.hash.includes('cookies')) document.getElementById('link-downloads')?.scrollIntoView({ behavior: 'smooth' }); });
    });
    return { account, app, motion, setMotion, setXxx, since, ck, cookieFile, saveCookies, onCookieFile, removeCookies };
  },
};
