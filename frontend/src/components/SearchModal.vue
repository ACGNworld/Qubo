<script setup lang="ts">
import { onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { Search, FileText, CheckSquare, HardDrive, Folder, X } from 'lucide-vue-next';
import { api } from '@/api/client';
import { useMetaStore } from '@/stores/meta';
import type { SearchResultItem } from '@/types/api';
import { formatBytes } from '@/utils/drive';

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
}>();

const router = useRouter();
const meta = useMetaStore();

const query = ref('');
const entityType = ref<'all' | 'note' | 'todo' | 'drive'>('all');
const tagId = ref('');
const includeArchived = ref(false);
const results = ref<SearchResultItem[]>([]);
const loading = ref(false);
const inputRef = ref<HTMLInputElement | null>(null);

let debounceTimer: ReturnType<typeof setTimeout> | null = null;

async function runSearch() {
  const q = query.value.trim();
  if (!q) {
    results.value = [];
    return;
  }
  loading.value = true;
  try {
    const params = new URLSearchParams({
      q,
      entity_type: entityType.value,
      include_archived: String(includeArchived.value),
    });
    if (tagId.value) params.set('tag_id', tagId.value);
    results.value = await api.get<SearchResultItem[]>(`/search?${params.toString()}`);
  } finally {
    loading.value = false;
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      if (meta.tags.length === 0) void meta.fetchAll();
      setTimeout(() => inputRef.value?.focus(), 30);
    }
  },
);

watch([entityType, tagId, includeArchived], () => {
  void runSearch();
});

watch(query, () => {
  if (debounceTimer) clearTimeout(debounceTimer);
  debounceTimer = setTimeout(() => {
    void runSearch();
  }, 200);
});

onMounted(() => {
  if (props.open) inputRef.value?.focus();
});

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

function highlight(text: string): string {
  const safe = escapeHtml(text);
  const q = query.value.trim();
  if (!q) return safe;
  const escapedQ = q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return safe.replace(
    new RegExp(`(${escapedQ})`, 'gi'),
    '<mark class="bg-amber-200 dark:bg-amber-700/70 text-inherit rounded px-0.5">$1</mark>',
  );
}

async function openResult(item: SearchResultItem) {
  emit('close');
  if (item.entity_type === 'note') {
    await router.push({ path: '/notes', query: { note_id: item.id, archived: item.is_archived ? '1' : undefined } });
  } else if (item.entity_type === 'todo') {
    await router.push({ path: '/todos', query: { todo_id: item.id, archived: item.is_archived ? '1' : undefined } });
  } else if (item.item_type === 'folder') {
    await router.push({ path: '/drive', query: { folder: item.id } });
  } else {
    await router.push({
      path: '/drive',
      query: { folder: item.parent_id ?? undefined, preview: item.id },
    });
  }
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-start justify-center bg-slate-900/45 pt-14 sm:pt-20 px-3"
    @click.self="emit('close')"
  >
    <div
      class="w-full max-w-2xl rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl overflow-hidden"
    >
      <!-- Search Input -->
      <div class="flex items-center gap-2.5 border-b border-slate-200 dark:border-slate-800 px-4 py-3">
        <Search class="h-4.5 w-4.5 text-slate-400 shrink-0" />
        <input
          ref="inputRef"
          v-model="query"
          type="text"
          placeholder="全局搜索笔记、待办或云盘文件（支持中文分词）..."
          class="flex-1 bg-transparent text-sm text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none"
        />
        <button
          type="button"
          @click="emit('close')"
          class="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Filter Bar -->
      <div
        class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-100 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/50 px-4 py-2 text-xs"
      >
        <div class="flex items-center gap-1.5">
          <button
            v-for="opt in [
              { id: 'all', label: '全部' },
              { id: 'note', label: '笔记' },
              { id: 'todo', label: '待办' },
              { id: 'drive', label: '云盘' },
            ]"
            :key="opt.id"
            type="button"
            @click="entityType = opt.id as 'all' | 'note' | 'todo' | 'drive'"
            class="rounded-md px-2.5 py-1 font-medium cursor-pointer"
            :class="
              entityType === opt.id
                ? 'bg-blue-600 text-white'
                : 'text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-slate-800'
            "
          >
            {{ opt.label }}
          </button>
        </div>

        <div class="flex items-center gap-3">
          <select
            v-if="meta.tags.length > 0"
            v-model="tagId"
            class="rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs text-slate-700 dark:text-slate-200"
          >
            <option value="">所有标签</option>
            <option v-for="t in meta.tags" :key="t.id" :value="t.id">#{{ t.name }}</option>
          </select>

          <label class="inline-flex items-center gap-1.5 text-slate-600 dark:text-slate-300 cursor-pointer">
            <input v-model="includeArchived" type="checkbox" class="accent-blue-600" />
            <span>含归档</span>
          </label>
        </div>
      </div>

      <!-- Results -->
      <div class="max-h-[58dvh] overflow-y-auto divide-y divide-slate-100 dark:divide-slate-800">
        <div v-if="loading" class="p-8 text-center text-xs text-slate-400">搜索中...</div>
        <div v-else-if="!query.trim()" class="p-8 text-center text-xs text-slate-400">
          输入关键词开始检索（快捷键 <kbd class="rounded border px-1 py-0.5">Ctrl+K</kbd> / <kbd class="rounded border px-1 py-0.5">Esc</kbd>）
        </div>
        <div v-else-if="results.length === 0" class="p-8 text-center text-xs text-slate-400">
          未找到匹配「{{ query }}」的内容
        </div>

        <button
          v-for="item in results"
          :key="`${item.entity_type}-${item.id}`"
          type="button"
          @click="openResult(item)"
          class="flex w-full items-start gap-3 px-4 py-3 text-left hover:bg-blue-50/60 dark:hover:bg-slate-800/70 transition-colors cursor-pointer"
        >
          <component
            :is="
              item.entity_type === 'note'
                ? FileText
                : item.entity_type === 'todo'
                  ? CheckSquare
                  : item.item_type === 'folder'
                    ? Folder
                    : HardDrive
            "
            class="mt-0.5 h-4 w-4 shrink-0"
            :class="
              item.entity_type === 'note'
                ? 'text-blue-600'
                : item.entity_type === 'todo'
                  ? 'text-emerald-600'
                  : item.item_type === 'folder'
                    ? 'text-amber-500'
                    : 'text-indigo-600'
            "
          />
          <div class="min-w-0 flex-1 space-y-1">
            <div class="flex items-center gap-2">
              <span
                class="text-sm font-medium text-slate-900 dark:text-slate-100 truncate"
                v-html="highlight(item.title)"
              />
              <span
                v-if="item.entity_type === 'drive'"
                class="rounded bg-indigo-50 dark:bg-indigo-950 px-1.5 py-0.5 text-[10px] text-indigo-600 dark:text-indigo-300 shrink-0"
              >
                {{ item.item_type === 'folder' ? '云盘文件夹' : formatBytes(item.size ?? 0) }}
              </span>
              <span
                v-if="item.is_archived"
                class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-500"
              >
                已归档
              </span>
              <span
                v-if="item.status === 'done'"
                class="rounded bg-emerald-50 dark:bg-emerald-950 px-1.5 py-0.5 text-[10px] text-emerald-600"
              >
                已完成
              </span>
            </div>
            <p
              v-if="item.snippet"
              class="text-xs text-slate-500 dark:text-slate-400 line-clamp-2"
              v-html="highlight(item.snippet)"
            />
          </div>
        </button>
      </div>
    </div>
  </div>
</template>
