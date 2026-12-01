<script setup lang="ts">
import { reactive, ref, watch } from 'vue';
import { X, Trash2, Archive, Link2 } from 'lucide-vue-next';
import { api } from '@/api/client';
import type { Note, Tag, Todo, TodoCategory } from '@/types/api';

const props = defineProps<{
  open: boolean;
  todo: Todo | null;
  categories: TodoCategory[];
  tags: Tag[];
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (
    e: 'save',
    payload: {
      id?: string;
      title: string;
      description: string;
      priority: number;
      due_at: number | null;
      remind_at: number | null;
      repeat_rule: string | null;
      category_id: string | null;
      tag_ids: string[];
      linked_note_ids: string[];
    },
  ): void;
  (e: 'toggle-archive', todo: Todo): void;
  (e: 'delete', id: string): void;
}>();

const availableNotes = ref<{ id: string; title: string }[]>([]);

const form = reactive({
  title: '',
  description: '',
  priority: 0,
  dueDateStr: '',
  dueTimeStr: '',
  remindDatetimeStr: '',
  repeatPreset: '' as '' | 'daily' | 'weekly' | 'monthly' | 'yearly' | 'custom_days',
  repeatEveryNDays: 3,
  category_id: '' as string,
  tag_ids: [] as string[],
  linked_note_ids: [] as string[],
});

function toLocalDateStr(ms: number): string {
  const d = new Date(ms);
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, '0');
  const dd = String(d.getDate()).padStart(2, '0');
  return `${yyyy}-${mm}-${dd}`;
}

function toLocalTimeStr(ms: number): string {
  const d = new Date(ms);
  const hh = String(d.getHours()).padStart(2, '0');
  const mi = String(d.getMinutes()).padStart(2, '0');
  if (hh === '23' && mi === '59') return '';
  return `${hh}:${mi}`;
}

function toDatetimeLocalStr(ms: number): string {
  const d = new Date(ms);
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, '0');
  const dd = String(d.getDate()).padStart(2, '0');
  const hh = String(d.getHours()).padStart(2, '0');
  const mi = String(d.getMinutes()).padStart(2, '0');
  return `${yyyy}-${mm}-${dd}T${hh}:${mi}`;
}

async function ensureNotesLoaded() {
  if (availableNotes.value.length > 0) return;
  try {
    const notes = await api.get<Note[]>('/notes');
    availableNotes.value = notes.map((n) => ({ id: n.id, title: n.title || '无标题笔记' }));
  } catch {
    // ignore
  }
}

watch(
  () => [props.open, props.todo] as const,
  ([isOpen, todo]) => {
    if (!isOpen) return;
    void ensureNotesLoaded();
    if (todo) {
      form.title = todo.title;
      form.description = todo.description;
      form.priority = todo.priority;
      form.dueDateStr = todo.due_at ? toLocalDateStr(todo.due_at) : '';
      form.dueTimeStr = todo.due_at ? toLocalTimeStr(todo.due_at) : '';
      form.remindDatetimeStr = todo.remind_at ? toDatetimeLocalStr(todo.remind_at) : '';
      form.category_id = todo.category_id ?? '';
      form.tag_ids = todo.tags.map((t) => t.id);
      form.linked_note_ids = todo.linked_notes.map((n) => n.id);

      const rule = todo.repeat_rule ?? '';
      if (rule === 'daily' || rule === 'weekly' || rule === 'monthly' || rule === 'yearly') {
        form.repeatPreset = rule;
      } else if (rule.startsWith('every_n_days:')) {
        form.repeatPreset = 'custom_days';
        form.repeatEveryNDays = Math.max(1, Number(rule.split(':')[1]) || 3);
      } else {
        form.repeatPreset = '';
      }
    } else {
      form.title = '';
      form.description = '';
      form.priority = 0;
      form.dueDateStr = '';
      form.dueTimeStr = '';
      form.remindDatetimeStr = '';
      form.repeatPreset = '';
      form.repeatEveryNDays = 3;
      form.category_id = '';
      form.tag_ids = [];
      form.linked_note_ids = [];
    }
  },
  { immediate: true },
);

function toggleTag(tagId: string) {
  const idx = form.tag_ids.indexOf(tagId);
  if (idx === -1) form.tag_ids.push(tagId);
  else form.tag_ids.splice(idx, 1);
}

function toggleNoteLink(noteId: string) {
  const idx = form.linked_note_ids.indexOf(noteId);
  if (idx === -1) form.linked_note_ids.push(noteId);
  else form.linked_note_ids.splice(idx, 1);
}

function handleSubmit() {
  const title = form.title.trim();
  if (!title) return;

  let due_at: number | null = null;
  if (form.dueDateStr) {
    const timePart = form.dueTimeStr || '23:59';
    const dt = new Date(`${form.dueDateStr}T${timePart}:00`);
    if (!Number.isNaN(dt.getTime())) {
      due_at = dt.getTime();
    }
  }

  let remind_at: number | null = null;
  if (form.remindDatetimeStr) {
    const dt = new Date(form.remindDatetimeStr);
    if (!Number.isNaN(dt.getTime())) {
      remind_at = dt.getTime();
    }
  }

  let repeat_rule: string | null = null;
  if (form.repeatPreset === 'custom_days') {
    repeat_rule = `every_n_days:${Math.max(1, Math.min(3650, Number(form.repeatEveryNDays) || 1))}`;
  } else if (form.repeatPreset) {
    repeat_rule = form.repeatPreset;
  }

  emit('save', {
    id: props.todo?.id,
    title,
    description: form.description,
    priority: form.priority,
    due_at,
    remind_at,
    repeat_rule,
    category_id: form.category_id || null,
    tag_ids: [...form.tag_ids],
    linked_note_ids: [...form.linked_note_ids],
  });
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-end sm:items-center justify-center bg-slate-900/45 p-0 sm:p-4"
    @click.self="emit('close')"
  >
    <div
      class="w-full sm:max-w-lg rounded-t-2xl sm:rounded-2xl bg-white dark:bg-slate-900 shadow-xl border border-slate-200 dark:border-slate-700 p-5 space-y-4 max-h-[92dvh] overflow-y-auto"
    >
      <div class="flex items-center justify-between">
        <h3 class="text-base font-semibold text-slate-900 dark:text-slate-100">
          {{ todo ? '编辑待办' : '新建待办' }}
        </h3>
        <button
          type="button"
          @click="emit('close')"
          class="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
        >
          <X class="h-4.5 w-4.5" />
        </button>
      </div>

      <form @submit.prevent="handleSubmit" class="space-y-3.5">
        <div>
          <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">待办标题</label>
          <input
            v-model="form.title"
            type="text"
            required
            placeholder="输入要完成的事项..."
            class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-blue-500 focus:outline-none"
          />
        </div>

        <div>
          <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">备注说明</label>
          <textarea
            v-model="form.description"
            rows="2"
            placeholder="补充上下文、链接或步骤..."
            class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-blue-500 focus:outline-none"
          />
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">截止日期</label>
            <input
              v-model="form.dueDateStr"
              type="date"
              class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm text-slate-900 dark:text-slate-100 focus:border-blue-500 focus:outline-none"
            />
          </div>
          <div>
            <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">截止时间（可选）</label>
            <input
              v-model="form.dueTimeStr"
              type="time"
              :disabled="!form.dueDateStr"
              class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm text-slate-900 dark:text-slate-100 disabled:opacity-50 focus:border-blue-500 focus:outline-none"
            />
          </div>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">指定提醒时间（可选）</label>
            <input
              v-model="form.remindDatetimeStr"
              type="datetime-local"
              class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-blue-500 focus:outline-none"
            />
          </div>
          <div>
            <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">重复周期</label>
            <div class="flex gap-1.5">
              <select
                v-model="form.repeatPreset"
                class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 text-sm text-slate-900 dark:text-slate-100 focus:outline-none"
              >
                <option value="">不重复</option>
                <option value="daily">每天</option>
                <option value="weekly">每周</option>
                <option value="monthly">每月</option>
                <option value="yearly">每年</option>
                <option value="custom_days">每隔 N 天</option>
              </select>
              <input
                v-if="form.repeatPreset === 'custom_days'"
                v-model.number="form.repeatEveryNDays"
                type="number"
                min="1"
                max="3650"
                class="w-16 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1.5 text-sm text-center"
              />
            </div>
          </div>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">优先级</label>
            <select
              v-model.number="form.priority"
              class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm text-slate-900 dark:text-slate-100 focus:outline-none"
            >
              <option :value="0">无优先级</option>
              <option :value="1">P3 · 低</option>
              <option :value="2">P2 · 中</option>
              <option :value="3">P1 · 高</option>
            </select>
          </div>
          <div>
            <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">清单分类</label>
            <select
              v-model="form.category_id"
              class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm text-slate-900 dark:text-slate-100 focus:outline-none"
            >
              <option value="">收集箱（未分类）</option>
              <option v-for="cat in categories" :key="cat.id" :value="cat.id">
                {{ cat.name }}
              </option>
            </select>
          </div>
        </div>

        <div v-if="tags.length > 0">
          <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1.5">标签</label>
          <div class="flex flex-wrap gap-1.5">
            <button
              v-for="tag in tags"
              :key="tag.id"
              type="button"
              @click="toggleTag(tag.id)"
              class="rounded-full px-2.5 py-0.5 text-xs font-medium border transition-colors cursor-pointer"
              :class="
                form.tag_ids.includes(tag.id)
                  ? 'border-blue-500 bg-blue-50 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                  : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300'
              "
            >
              # {{ tag.name }}
            </button>
          </div>
        </div>

        <div v-if="availableNotes.length > 0">
          <label class="flex items-center gap-1 text-xs font-medium text-slate-600 dark:text-slate-300 mb-1.5">
            <Link2 class="h-3.5 w-3.5" />
            <span>关联笔记</span>
          </label>
          <div class="max-h-28 overflow-y-auto flex flex-wrap gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 p-2 bg-slate-50/50 dark:bg-slate-800/50">
            <button
              v-for="note in availableNotes"
              :key="note.id"
              type="button"
              @click="toggleNoteLink(note.id)"
              class="rounded-md px-2 py-0.5 text-xs border cursor-pointer truncate max-w-[180px]"
              :class="
                form.linked_note_ids.includes(note.id)
                  ? 'border-blue-500 bg-blue-50 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                  : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-600 dark:text-slate-300'
              "
            >
              {{ note.title }}
            </button>
          </div>
        </div>

        <div class="flex items-center justify-between pt-2 border-t border-slate-100 dark:border-slate-800">
          <div v-if="todo" class="flex items-center gap-2">
            <button
              type="button"
              @click="emit('toggle-archive', todo)"
              class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
            >
              <Archive class="h-3.5 w-3.5" />
              {{ todo.is_archived ? '取消归档' : '归档' }}
            </button>
            <button
              type="button"
              @click="emit('delete', todo.id)"
              class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/50 cursor-pointer"
            >
              <Trash2 class="h-3.5 w-3.5" />
              删除
            </button>
          </div>
          <span v-else />

          <div class="flex items-center gap-2">
            <button
              type="button"
              @click="emit('close')"
              class="rounded-lg px-3.5 py-1.5 text-sm text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
            >
              取消
            </button>
            <button
              type="submit"
              class="rounded-lg bg-blue-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-blue-700 cursor-pointer"
            >
              保存
            </button>
          </div>
        </div>
      </form>
    </div>
  </div>
</template>
