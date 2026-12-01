<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { X, Link2, Copy, RefreshCw, Trash2, Check } from 'lucide-vue-next';
import { api } from '@/api/client';
import type { NoteShare } from '@/types/api';

const props = defineProps<{
  open: boolean;
  noteId: string;
  noteTitle: string;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
}>();

const share = ref<NoteShare | null>(null);
const loading = ref(false);
const expiryDays = ref<'never' | '1' | '7' | '30'>('never');
const copied = ref(false);

const shareUrl = computed(() => {
  if (!share.value) return '';
  return `${window.location.origin}/share/${share.value.share_token}`;
});

async function loadShare() {
  if (!props.noteId) return;
  loading.value = true;
  try {
    share.value = await api.get<NoteShare | null>(`/notes/${props.noteId}/share`);
  } finally {
    loading.value = false;
  }
}

watch(
  () => [props.open, props.noteId] as const,
  ([isOpen]) => {
    copied.value = false;
    if (isOpen) void loadShare();
  },
);

function calcExpiresAt(): number | null {
  if (expiryDays.value === 'never') return null;
  return Date.now() + Number(expiryDays.value) * 86_400_000;
}

async function createOrUpdate(regenerate = false) {
  loading.value = true;
  try {
    share.value = await api.post<NoteShare>(`/notes/${props.noteId}/share`, {
      expires_at: calcExpiresAt(),
      regenerate,
    });
  } finally {
    loading.value = false;
  }
}

async function revokeShare() {
  loading.value = true;
  try {
    await api.delete(`/notes/${props.noteId}/share`);
    share.value = null;
  } finally {
    loading.value = false;
  }
}

async function copyUrl() {
  if (!shareUrl.value) return;
  await navigator.clipboard.writeText(shareUrl.value);
  copied.value = true;
  setTimeout(() => {
    copied.value = false;
  }, 1800);
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4"
    @click.self="emit('close')"
  >
    <div
      class="w-full max-w-md rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 p-5 shadow-xl space-y-4"
    >
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2 text-sm font-semibold text-slate-900 dark:text-slate-100">
          <Link2 class="h-4 w-4 text-blue-600" />
          <span>只读分享：{{ noteTitle || '无标题笔记' }}</span>
        </div>
        <button
          type="button"
          @click="emit('close')"
          class="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <p class="text-xs text-slate-500 dark:text-slate-400">
        开启后，持有链接的访客无需登录即可只读浏览本篇笔记及文内引用的图片/附件；若将笔记移入回收站，链接会自动失效。
      </p>

      <div class="space-y-2">
        <label class="block text-xs font-medium text-slate-600 dark:text-slate-300">有效期</label>
        <select
          v-model="expiryDays"
          class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm text-slate-800 dark:text-slate-100"
        >
          <option value="never">永久有效（直到手动撤销）</option>
          <option value="1">1 天后过期</option>
          <option value="7">7 天后过期</option>
          <option value="30">30 天后过期</option>
        </select>
      </div>

      <div v-if="share" class="space-y-3 rounded-xl border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/60 p-3">
        <div class="flex items-center gap-2">
          <input
            :value="shareUrl"
            readonly
            class="flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 focus:outline-none"
          />
          <button
            type="button"
            @click="copyUrl"
            class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer shrink-0"
          >
            <Check v-if="copied" class="h-3.5 w-3.5" />
            <Copy v-else class="h-3.5 w-3.5" />
            {{ copied ? '已复制' : '复制' }}
          </button>
        </div>

        <p v-if="share.expires_at" class="text-[11px] text-slate-500">
          过期时间：{{ new Date(share.expires_at).toLocaleString('zh-CN') }}
        </p>

        <div class="flex items-center justify-between pt-1">
          <button
            type="button"
            :disabled="loading"
            @click="createOrUpdate(true)"
            class="inline-flex items-center gap-1 text-xs text-slate-600 dark:text-slate-300 hover:text-blue-600 cursor-pointer"
          >
            <RefreshCw class="h-3.5 w-3.5" />
            重置链接（旧链接失效）
          </button>
          <button
            type="button"
            :disabled="loading"
            @click="revokeShare"
            class="inline-flex items-center gap-1 text-xs text-rose-600 hover:underline cursor-pointer"
          >
            <Trash2 class="h-3.5 w-3.5" />
            撤销分享
          </button>
        </div>
      </div>

      <div v-else class="flex justify-end">
        <button
          type="button"
          :disabled="loading"
          @click="createOrUpdate(false)"
          class="rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 cursor-pointer"
        >
          {{ loading ? '生成中...' : '生成只读分享链接' }}
        </button>
      </div>
    </div>
  </div>
</template>
