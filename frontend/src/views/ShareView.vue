<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { useRoute } from 'vue-router';
import { Sun, Moon } from 'lucide-vue-next';
import MarkdownPreview from '@/components/MarkdownPreview.vue';
import { api, ApiError } from '@/api/client';
import { useSettingsStore } from '@/stores/settings';
import type { PublicShareNote } from '@/types/api';

const route = useRoute();
const settingsStore = useSettingsStore();

const note = ref<PublicShareNote | null>(null);
const loading = ref(true);
const errorMsg = ref('');

onMounted(async () => {
  const token = String(route.params.token ?? '');
  try {
    note.value = await api.get<PublicShareNote>(`/public/shares/${encodeURIComponent(token)}`);
  } catch (err) {
    errorMsg.value = err instanceof ApiError ? err.message : '分享链接不存在或已失效';
  } finally {
    loading.value = false;
  }
});
</script>

<template>
  <div class="min-h-dvh bg-slate-50 dark:bg-slate-950 text-slate-900 dark:text-slate-100">
    <header
      class="sticky top-0 z-20 border-b border-slate-200 dark:border-slate-800 bg-white/90 dark:bg-slate-900/90 backdrop-blur-xs"
    >
      <div class="mx-auto max-w-3xl px-4 py-3 flex items-center justify-between">
        <div class="flex items-center gap-2 text-sm font-semibold">
          <span class="flex h-7 w-7 items-center justify-center rounded-lg bg-blue-600 text-white text-xs font-bold">
            M
          </span>
          <span>MyTodo · 只读分享</span>
        </div>

        <button
          type="button"
          @click="settingsStore.cycleTheme()"
          class="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
          title="切换主题"
        >
          <Sun v-if="settingsStore.settings.theme === 'dark'" class="h-4 w-4" />
          <Moon v-else class="h-4 w-4" />
        </button>
      </div>
    </header>

    <main class="mx-auto max-w-3xl px-4 py-8">
      <div v-if="loading" class="py-16 text-center text-sm text-slate-400">正在加载分享内容...</div>

      <div
        v-else-if="errorMsg"
        class="rounded-2xl border border-rose-200 dark:border-rose-900 bg-white dark:bg-slate-900 p-8 text-center space-y-2"
      >
        <p class="text-base font-medium text-rose-600">{{ errorMsg }}</p>
        <p class="text-xs text-slate-400">链接可能已被作者撤销、过期，或原笔记已删除。</p>
      </div>

      <article
        v-else-if="note"
        class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-6 sm:p-10 shadow-xs space-y-6"
      >
        <div class="border-b border-slate-100 dark:border-slate-800 pb-4 space-y-1.5">
          <h1 class="text-2xl font-bold text-slate-900 dark:text-slate-50">{{ note.title }}</h1>
          <p class="text-xs text-slate-400">
            最后更新：{{ new Date(note.updated_at).toLocaleString('zh-CN') }}
            <span v-if="note.expires_at">
              · 有效期至 {{ new Date(note.expires_at).toLocaleString('zh-CN') }}
            </span>
          </p>
        </div>

        <MarkdownPreview :content="note.content_md" />
      </article>
    </main>
  </div>
</template>
