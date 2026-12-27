// Making, renaming and deleting a group of lists, and choosing the lists in it.
import { store, saveGroup, deleteGroup } from '../store.js';
import { navigate, route } from '../router.js';

export const GroupEditor = {
  props: { group: Object }, // null: a new group
  emits: ['close'],
  data() {
    return {
      store,
      name: this.group?.name || '',
      listIds: this.group ? store.lists.filter((l) => l.groupId === this.group.id).map((l) => l.id) : [],
      busy: false,
    };
  },
  methods: {
    toggle(id) {
      this.listIds = this.listIds.includes(id) ? this.listIds.filter((x) => x !== id) : [...this.listIds, id];
    },
    /** the other group a list would leave, if any */
    otherGroup(l) {
      return l.groupId && l.groupId !== this.group?.id ? store.groups.find((g) => g.id === l.groupId)?.name : null;
    },
    async save() {
      if (!this.name.trim() || this.busy) return;
      this.busy = true;
      const g = await saveGroup(this.group, { name: this.name, listIds: this.listIds });
      this.busy = false;
      if (g) this.$emit('close');
    },
    async remove() {
      this.busy = true;
      const ok = await deleteGroup(this.group);
      this.busy = false;
      if (!ok) return;
      if (route.path === `/group/${this.group.id}`) navigate('/inbox', { replace: true });
      this.$emit('close');
    },
  },
  template: /*html*/ `
    <Modal :title="group ? 'Edit group' : 'New group'" @close="$emit('close')">
      <form @submit.prevent="save" class="space-y-5">
        <Field label="Name"><input class="input" v-model="name" maxlength="80" required placeholder="e.g. Home, Work, Hobbies" /></Field>
        <div v-if="store.lists.length">
          <span class="mb-2 block text-[13px] font-medium text-ink-2">Lists in this group</span>
          <div class="space-y-0.5">
            <button v-for="l in store.lists" :key="l.id" type="button" role="checkbox" :aria-checked="listIds.includes(l.id)" @click="toggle(l.id)"
              class="flex w-full items-center gap-3 rounded-xl px-3 py-2 text-sm font-medium text-ink-2 transition hover:bg-surface-2 hover:text-ink">
              <span class="grid h-6 w-6 place-items-center rounded-lg" :style="{ background: l.color + '22', color: l.color }"><Icon :name="l.icon" :size="14" :stroke="2.2" /></span>
              <span class="flex min-w-0 flex-1"><span class="truncate">{{ l.name }}</span></span>
              <span v-if="otherGroup(l)" class="text-xs text-ink-3">{{ listIds.includes(l.id) ? 'moves from' : 'in' }} {{ otherGroup(l) }}</span>
              <Icon :name="listIds.includes(l.id) ? 'circle-check' : 'circle'" :size="18" :class="listIds.includes(l.id) ? 'text-brand' : 'text-ink-3'" />
            </button>
          </div>
        </div>
        <button type="submit" class="hidden"></button>
      </form>
      <template #footer>
        <div class="flex w-full items-center justify-between gap-2">
          <Btn v-if="group" variant="danger-ghost" icon="trash-2" title="Its lists and their tasks stay" :disabled="busy" @click="remove">Delete group</Btn><span v-else></span>
          <div class="flex gap-2">
            <Btn variant="secondary" @click="$emit('close')">Cancel</Btn>
            <Btn @click="save" :loading="busy" :disabled="!name.trim()">{{ group ? 'Save' : 'Create group' }}</Btn>
          </div>
        </div>
      </template>
    </Modal>`,
};
