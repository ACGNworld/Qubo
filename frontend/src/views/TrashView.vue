<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { Trash2, RotateCcw, FileText, CheckSquare, HardDrive, Folder } from 'lucide-vue-next';
import AppShell from '@/components/AppShell.vue';
import { api } from '@/api/client';
import type { TrashItem } from '@/types/api';
import { formatBytes } from '@/utils/drive';

const items = ref<TrashItem[]>([]);
const filterType = ref<'all' | 'note' | 'todo' | 'drive'>('all');
const loading = ref(false);

const filteredItems = computed(() =>
  filterType.value === 'all'
    ? items.value
    : items.value.filter((x) => x.entity_type === filterType.value),
);

async function loadTrash() {
  loading.value = true;
  try {
    items.value = await api.get<TrashItem[]>('/trash');
  } finally {
    loading.value = false;
  }
}

onMounted(() => {
  void loadTrash();
});

async function restoreItem(item: TrashItem) {
  await api.post('/trash/restore', { entity_type: item.entity_type, id: item.id });
  items.value = items.value.filter((x) => !(x.entity_type === item.entity_type && x.id === item.id));
}

async function purgeItem(item: TrashItem) {
  if (!window.confirm(`确定彻底删除「${item.title}」吗？此操作不可恢复！`)) return;
  await api.delete(`/trash/${item.entity_type}/${item.id}`);
  items.value = items.value.filter((x) => !(x.entity_type === item.entity_type && x.id === item.id));
}

async function emptyTrash() {
  if (items.value.length === 0) return;
  if (!window.confirm('确定清空回收站中所有项目吗？此操作不可恢复！')) return;
  await api.delete('/trash');
  items.value = [];
}
</script>

<template>
  <AppShell>
    <div class="h-full overflow-y-auto bg-slate-50/50 dark:bg-slate-950 p-4 sm:p-8">
      <div class="mx-auto max-w-3xl space-y-5">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 class="text-xl font-semibold text-slate-900 dark:text-slate-100">回收站</h1>
            <p class="text-xs text-slate-500 dark:text-slate-400 mt-1">
              已删除的笔记、待办与云盘文件会在此保留 30 天，到期后自动彻底清理并释放磁盘空间。
            </p>
          </div>

          <button
            v-if="items.length > 0"
            type="button"
            @click="emptyTrash"
            class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 dark:border-rose-900 bg-rose-50 dark:bg-rose-950/60 px-3.5 py-2 text-xs font-medium text-rose-700 dark:text-rose-400 hover:bg-rose-100 cursor-pointer"
          >
            <Trash2 class="h-3.5 w-3.5" />
            清空回收站
          </button>
        </div>

        <!-- Type Filter Tabs -->
        <div class="flex flex-wrap items-center gap-1.5 text-xs">
          <button
            v-for="tab in [
              { id: 'all', label: '全部' },
              { id: 'note', label: '笔记' },
              { id: 'todo', label: '待办' },
              { id: 'drive', label: '云盘' },
            ]"
            :key="tab.id"
            type="button"
            @click="filterType = tab.id as 'all' | 'note' | 'todo' | 'drive'"
            class="rounded-lg px-3 py-1.5 font-medium cursor-pointer"
            :class="
              filterType === tab.id
                ? 'bg-blue-600 text-white'
                : 'bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 text-slate-600 dark:text-slate-300'
            "
          >
            {{ tab.label }}
          </button>
        </div>

        <div
          v-if="loading"
          class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-10 text-center text-xs text-slate-400"
        >
          加载中...
        </div>

        <div
          v-else-if="filteredItems.length === 0"
          class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-12 text-center text-sm text-slate-400"
        >
          回收站空空如也
        </div>

        <div
          v-else
          class="divide-y divide-slate-100 dark:divide-slate-800 rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden"
        >
          <div
            v-for="item in filteredItems"
            :key="`${item.entity_type}-${item.id}`"
            class="flex flex-wrap items-center justify-between gap-3 px-4 py-3.5"
          >
            <div class="flex items-start gap-3 min-w-0 flex-1">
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
                class="mt-0.5 h-4.5 w-4.5 shrink-0"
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
              <div class="min-w-0">
                <div class="flex items-center gap-2">
                  <span class="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                    {{ item.title }}
                  </span>
                  <span class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-500 shrink-0">
                    {{
                      item.entity_type === 'note'
                        ? '笔记'
                        : item.entity_type === 'todo'
                          ? '待办'
                          : item.item_type === 'folder'
                            ? '云盘文件夹'
                            : `云盘 · ${formatBytes(item.size ?? 0)}`
                    }}
                  </span>
                </div>
                <p v-if="item.snippet" class="text-xs text-slate-500 dark:text-slate-400 line-clamp-1 mt-0.5">
                  {{ item.snippet }}
                </p>
                <p class="text-[11px] text-slate-400 mt-0.5">
                  删除于 {{ new Date(item.deleted_at).toLocaleString('zh-CN') }}
                </p>
              </div>
            </div>

            <div class="flex items-center gap-2 text-xs shrink-0">
              <button
                type="button"
                @click="restoreItem(item)"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                还原
              </button>
              <button
                type="button"
                @click="purgeItem(item)"
                class="inline-flex items-center gap-1 rounded-lg border border-rose-200 dark:border-rose-900 px-2.5 py-1.5 text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/50 cursor-pointer"
              >
                <Trash2 class="h-3.5 w-3.5" />
                彻底删除
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </AppShell>
</template>
