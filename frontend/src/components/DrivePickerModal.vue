<script setup lang="ts">
import { ref, watch } from 'vue';
import {
  X,
  Folder,
  File as FileIcon,
  Image as ImageIcon,
  Search,
  Upload,
  Check,
  ChevronRight,
  Home,
} from 'lucide-vue-next';
import { api } from '@/api/client';
import type { DriveBreadcrumb, DriveItem, DriveListResponse } from '@/types/api';
import { formatBytes, isPreviewableImage, uploadDriveFileWithProgress } from '@/utils/drive';

const props = defineProps<{
  open: boolean;
  multiple?: boolean;
  title?: string;
  initialSelectedIds?: string[];
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'confirm', items: DriveItem[]): void;
}>();

const currentParentId = ref<string | null>(null);
const breadcrumbs = ref<DriveBreadcrumb[]>([]);
const items = ref<DriveItem[]>([]);
const searchQuery = ref('');
const loading = ref(false);
const uploading = ref(false);
const errorMsg = ref('');

const selectedMap = ref<Map<string, DriveItem>>(new Map());
const uploadInputRef = ref<HTMLInputElement | null>(null);

async function loadFolder(parentId: string | null) {
  loading.value = true;
  errorMsg.value = '';
  try {
    const sp = new URLSearchParams();
    if (searchQuery.value.trim()) {
      sp.set('q', searchQuery.value.trim());
    } else if (parentId) {
      sp.set('parent_id', parentId);
    }
    const res = await api.get<DriveListResponse>(
      `/drive/items${sp.toString() ? `?${sp.toString()}` : ''}`,
    );
    currentParentId.value = res.parent_id;
    breadcrumbs.value = res.breadcrumbs;
    items.value = res.items;
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : '加载云盘文件失败';
  } finally {
    loading.value = false;
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      searchQuery.value = '';
      selectedMap.value = new Map();
      void loadFolder(null);
    }
  },
);

let searchTimer: ReturnType<typeof setTimeout> | null = null;
watch(searchQuery, () => {
  if (!props.open) return;
  if (searchTimer) clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    void loadFolder(currentParentId.value);
  }, 200);
});

function toggleSelect(item: DriveItem) {
  if (item.item_type === 'folder') {
    searchQuery.value = '';
    void loadFolder(item.id);
    return;
  }
  const next = new Map(selectedMap.value);
  if (props.multiple) {
    if (next.has(item.id)) next.delete(item.id);
    else next.set(item.id, item);
  } else {
    next.clear();
    next.set(item.id, item);
  }
  selectedMap.value = next;
}

async function handleQuickUpload(e: Event) {
  const input = e.target as HTMLInputElement;
  if (!input.files || input.files.length === 0) return;
  uploading.value = true;
  errorMsg.value = '';
  try {
    for (const file of Array.from(input.files)) {
      const created = await uploadDriveFileWithProgress(file, currentParentId.value);
      for (const c of created) {
        const next = new Map(selectedMap.value);
        if (!props.multiple) next.clear();
        next.set(c.id, c);
        selectedMap.value = next;
      }
    }
    await loadFolder(currentParentId.value);
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : '上传失败';
  } finally {
    uploading.value = false;
    input.value = '';
  }
}

function handleConfirm() {
  const chosen = Array.from(selectedMap.value.values());
  if (chosen.length === 0) return;
  emit('confirm', chosen);
  emit('close');
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 p-4"
    @click.self="emit('close')"
  >
    <div
      class="flex max-h-[82dvh] w-full max-w-2xl flex-col rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl overflow-hidden"
    >
      <!-- Header -->
      <div class="flex items-center justify-between border-b border-slate-100 dark:border-slate-800 px-4 py-3">
        <h3 class="text-sm font-semibold">{{ title || '选择云盘文件' }}</h3>
        <button
          type="button"
          @click="emit('close')"
          class="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Search + Upload Bar -->
      <div class="flex flex-wrap items-center gap-2 border-b border-slate-100 dark:border-slate-800 px-4 py-2.5 bg-slate-50/70 dark:bg-slate-950/50">
        <div class="relative flex-1 min-w-[180px]">
          <Search class="absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
          <input
            v-model="searchQuery"
            type="text"
            placeholder="搜索云盘文件名..."
            class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 pl-8 pr-3 py-1.5 text-xs focus:outline-none focus:border-blue-500"
          />
        </div>

        <input ref="uploadInputRef" type="file" multiple class="hidden" @change="handleQuickUpload" />
        <button
          type="button"
          :disabled="uploading"
          @click="uploadInputRef?.click()"
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:hover:bg-slate-700 cursor-pointer"
        >
          <Upload class="h-3.5 w-3.5" />
          <span>{{ uploading ? '上传中...' : '直接上传到当前目录' }}</span>
        </button>
      </div>

      <!-- Breadcrumbs -->
      <div
        v-if="!searchQuery.trim()"
        class="flex items-center gap-1 overflow-x-auto border-b border-slate-100 dark:border-slate-800 px-4 py-2 text-xs text-slate-500"
      >
        <button
          type="button"
          @click="loadFolder(null)"
          class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
        >
          <Home class="h-3.5 w-3.5" />
          <span>云盘根目录</span>
        </button>
        <template v-for="bc in breadcrumbs" :key="bc.id">
          <ChevronRight class="h-3 w-3 shrink-0" />
          <button
            type="button"
            @click="loadFolder(bc.id)"
            class="rounded px-1.5 py-0.5 hover:bg-slate-100 dark:hover:bg-slate-800 truncate max-w-[140px] cursor-pointer"
          >
            {{ bc.name }}
          </button>
        </template>
      </div>

      <!-- List -->
      <div class="flex-1 overflow-y-auto divide-y divide-slate-100 dark:divide-slate-800">
        <p v-if="errorMsg" class="p-4 text-center text-xs text-rose-500">{{ errorMsg }}</p>
        <div v-else-if="loading" class="p-8 text-center text-xs text-slate-400">加载中...</div>
        <div v-else-if="items.length === 0" class="p-8 text-center text-xs text-slate-400">
          当前目录暂无文件
        </div>
        <button
          v-for="item in items"
          :key="item.id"
          type="button"
          @click="toggleSelect(item)"
          class="flex w-full items-center gap-3 px-4 py-2.5 text-left text-xs hover:bg-blue-50/50 dark:hover:bg-slate-800/70 cursor-pointer"
          :class="selectedMap.has(item.id) ? 'bg-blue-50 dark:bg-blue-950/50' : ''"
        >
          <div class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-slate-100 dark:bg-slate-800">
            <Folder v-if="item.item_type === 'folder'" class="h-4 w-4 text-amber-500" />
            <ImageIcon
              v-else-if="isPreviewableImage(item.mime_type, item.name)"
              class="h-4 w-4 text-emerald-500"
            />
            <FileIcon v-else class="h-4 w-4 text-blue-500" />
          </div>
          <div class="min-w-0 flex-1">
            <div class="truncate font-medium text-slate-800 dark:text-slate-100">{{ item.name }}</div>
            <div class="text-[11px] text-slate-400">
              {{ item.item_type === 'folder' ? '文件夹 · 点击进入' : formatBytes(item.size) }}
            </div>
          </div>
          <div
            v-if="item.item_type === 'file'"
            class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full border"
            :class="
              selectedMap.has(item.id)
                ? 'border-blue-600 bg-blue-600 text-white'
                : 'border-slate-300 dark:border-slate-600'
            "
          >
            <Check v-if="selectedMap.has(item.id)" class="h-3 w-3" />
          </div>
        </button>
      </div>

      <!-- Footer -->
      <div class="flex items-center justify-between border-t border-slate-100 dark:border-slate-800 px-4 py-3 text-xs">
        <span class="text-slate-500">已选择 {{ selectedMap.size }} 个文件</span>
        <div class="flex items-center gap-2">
          <button
            type="button"
            @click="emit('close')"
            class="rounded-lg border border-slate-200 dark:border-slate-700 px-3 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
          >
            取消
          </button>
          <button
            type="button"
            :disabled="selectedMap.size === 0"
            @click="handleConfirm"
            class="rounded-lg bg-blue-600 px-4 py-1.5 font-medium text-white hover:bg-blue-700 disabled:opacity-40 cursor-pointer"
          >
            确认插入
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
