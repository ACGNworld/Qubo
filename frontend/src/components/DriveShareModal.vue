<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  Share2,
  Copy,
  RefreshCw,
  Trash2,
  X,
  Check,
  Lock,
  Shuffle,
  Folder,
  File as FileIcon,
} from 'lucide-vue-next';
import { api, ApiError } from '@/api/client';
import type { DriveItem, DriveShare } from '@/types/api';

const props = defineProps<{
  open: boolean;
  item: Pick<DriveItem, 'id' | 'name' | 'item_type'> | null;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'changed'): void;
}>();

const share = ref<DriveShare | null>(null);
const loading = ref(false);
const saving = ref(false);
const errorMsg = ref('');
const copiedType = ref<'' | 'link' | 'all'>('');

const expireOption = ref<'never' | '1d' | '7d' | '30d'>('7d');
const enablePassword = ref(false);
const passwordInput = ref('');
const lastPlainPassword = ref('');

const shareUrl = computed(() => {
  if (!share.value) return '';
  return `${window.location.origin}/drive-share/${share.value.share_token}`;
});

function generateRandomCode() {
  const chars = 'abcdefghjkmnpqrstuvwxyz23456789';
  let out = '';
  for (let i = 0; i < 4; i++) {
    out += chars[Math.floor(Math.random() * chars.length)];
  }
  passwordInput.value = out;
  enablePassword.value = true;
}

async function loadShare() {
  if (!props.item) return;
  loading.value = true;
  errorMsg.value = '';
  passwordInput.value = '';
  lastPlainPassword.value = '';
  try {
    share.value = await api.get<DriveShare | null>(`/drive/items/${props.item.id}/share`);
    enablePassword.value = Boolean(share.value?.has_password);
  } catch (err) {
    errorMsg.value = err instanceof ApiError ? err.message : '加载分享信息失败';
  } finally {
    loading.value = false;
  }
}

watch(
  () => [props.open, props.item?.id],
  ([isOpen]) => {
    if (isOpen && props.item) {
      void loadShare();
    }
  },
);

function computeExpiresAt(): number | null {
  const now = Date.now();
  const day = 86_400_000;
  if (expireOption.value === '1d') return now + day;
  if (expireOption.value === '7d') return now + 7 * day;
  if (expireOption.value === '30d') return now + 30 * day;
  return null;
}

async function saveShare(regenerate = false) {
  if (!props.item) return;
  saving.value = true;
  errorMsg.value = '';
  try {
    const payload: {
      expires_at: number | null;
      password?: string | null;
      regenerate?: boolean;
    } = {
      expires_at: computeExpiresAt(),
      regenerate,
    };

    if (!enablePassword.value) {
      payload.password = null;
    } else if (passwordInput.value.trim()) {
      payload.password = passwordInput.value.trim();
    } else if (!share.value?.has_password) {
      generateRandomCode();
      payload.password = passwordInput.value.trim();
    }

    share.value = await api.post<DriveShare>(`/drive/items/${props.item.id}/share`, payload);
    if (payload.password) {
      lastPlainPassword.value = payload.password;
      passwordInput.value = '';
    } else if (payload.password === null) {
      lastPlainPassword.value = '';
    }
    enablePassword.value = share.value.has_password;
    emit('changed');
  } catch (err) {
    errorMsg.value = err instanceof ApiError ? err.message : '保存分享失败';
  } finally {
    saving.value = false;
  }
}

async function revokeShare() {
  if (!props.item) return;
  if (!window.confirm('确定撤销外链分享吗？撤销后原链接将立即失效。')) return;
  saving.value = true;
  try {
    await api.delete(`/drive/items/${props.item.id}/share`);
    share.value = null;
    enablePassword.value = false;
    passwordInput.value = '';
    lastPlainPassword.value = '';
    emit('changed');
  } finally {
    saving.value = false;
  }
}

async function copyShareText(includeCode: boolean) {
  if (!shareUrl.value) return;
  const text =
    includeCode && lastPlainPassword.value
      ? `链接：${shareUrl.value}\n提取码：${lastPlainPassword.value}`
      : shareUrl.value;
  try {
    await navigator.clipboard.writeText(text);
    copiedType.value = includeCode ? 'all' : 'link';
    setTimeout(() => {
      copiedType.value = '';
    }, 1800);
  } catch {
    // ignore
  }
}
</script>

<template>
  <div
    v-if="open && item"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4"
    @click.self="emit('close')"
  >
    <div
      class="w-full max-w-md rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 p-5 shadow-2xl space-y-4"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <Share2 class="h-4.5 w-4.5 text-blue-600 shrink-0" />
          <h2 class="text-sm font-semibold truncate">外链分享</h2>
        </div>
        <button
          type="button"
          @click="emit('close')"
          class="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="flex items-center gap-2 rounded-xl bg-slate-50 dark:bg-slate-800/60 px-3 py-2 text-xs">
        <Folder v-if="item.item_type === 'folder'" class="h-4 w-4 text-amber-500 shrink-0" />
        <FileIcon v-else class="h-4 w-4 text-blue-500 shrink-0" />
        <span class="truncate font-medium text-slate-700 dark:text-slate-200">{{ item.name }}</span>
        <span class="shrink-0 rounded bg-slate-200/70 dark:bg-slate-700 px-1.5 py-0.5 text-[10px]">
          {{ item.item_type === 'folder' ? '文件夹' : '文件' }}
        </span>
      </div>

      <p v-if="errorMsg" class="rounded-lg bg-rose-50 dark:bg-rose-950 px-3 py-2 text-xs text-rose-600 dark:text-rose-300">
        {{ errorMsg }}
      </p>

      <div v-if="loading" class="py-6 text-center text-xs text-slate-400">加载中...</div>

      <div v-else class="space-y-4">
        <!-- Expiry -->
        <div class="space-y-1.5">
          <label class="text-xs font-medium text-slate-600 dark:text-slate-300">有效期</label>
          <div class="grid grid-cols-4 gap-1.5 text-xs">
            <button
              v-for="opt in [
                { id: '1d', label: '1 天' },
                { id: '7d', label: '7 天' },
                { id: '30d', label: '30 天' },
                { id: 'never', label: '永久' },
              ]"
              :key="opt.id"
              type="button"
              @click="expireOption = opt.id as 'never' | '1d' | '7d' | '30d'"
              class="rounded-lg border py-1.5 font-medium cursor-pointer"
              :class="
                expireOption === opt.id
                  ? 'border-blue-500 bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-300'
                  : 'border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300'
              "
            >
              {{ opt.label }}
            </button>
          </div>
        </div>

        <!-- Extraction Code -->
        <div class="space-y-2">
          <label class="inline-flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-slate-200 cursor-pointer">
            <input v-model="enablePassword" type="checkbox" class="accent-blue-600" />
            <Lock class="h-3.5 w-3.5 text-slate-400" />
            <span>启用提取码保护</span>
          </label>

          <div v-if="enablePassword" class="flex items-center gap-2">
            <input
              v-model="passwordInput"
              type="text"
              maxlength="32"
              :placeholder="
                share?.has_password ? '留空保持原提取码，或输入新提取码（4-32位）' : '输入 4-32 位提取码或点击随机生成'
              "
              class="flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-xs focus:outline-none focus:border-blue-500"
            />
            <button
              type="button"
              @click="generateRandomCode"
              class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 text-xs hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer shrink-0"
              title="随机生成 4 位提取码"
            >
              <Shuffle class="h-3.5 w-3.5" />
              随机
            </button>
          </div>
        </div>

        <!-- Active Share Link Box -->
        <div v-if="share" class="space-y-3 border-t border-slate-100 dark:border-slate-800 pt-3">
          <div class="flex items-center gap-2">
            <input
              :value="shareUrl"
              readonly
              class="flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-2.5 py-1.5 text-xs"
            />
            <button
              type="button"
              @click="copyShareText(false)"
              class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer shrink-0"
            >
              <Check v-if="copiedType === 'link'" class="h-3.5 w-3.5" />
              <Copy v-else class="h-3.5 w-3.5" />
              {{ copiedType === 'link' ? '已复制' : '复制' }}
            </button>
          </div>

          <div
            v-if="lastPlainPassword"
            class="flex items-center justify-between rounded-lg bg-emerald-50 dark:bg-emerald-950/60 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-300"
          >
            <span>当前提取码：<strong class="font-mono tracking-wider">{{ lastPlainPassword }}</strong></span>
            <button
              type="button"
              @click="copyShareText(true)"
              class="underline font-medium cursor-pointer"
            >
              {{ copiedType === 'all' ? '已复制全部' : '复制链接+提取码' }}
            </button>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2 text-[11px] text-slate-400">
            <span>
              {{ share.expires_at ? `过期：${new Date(share.expires_at).toLocaleString('zh-CN')}` : '永久有效' }}
              · {{ share.has_password ? '需提取码' : '免提取码' }}
              · 下载 {{ share.download_count }} 次
            </span>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
            <div class="flex items-center gap-2">
              <button
                type="button"
                :disabled="saving"
                @click="saveShare(false)"
                class="rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50 cursor-pointer"
              >
                保存修改
              </button>
              <button
                type="button"
                :disabled="saving"
                @click="saveShare(true)"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 text-xs hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
              >
                <RefreshCw class="h-3.5 w-3.5" />
                重置链接
              </button>
            </div>

            <button
              type="button"
              :disabled="saving"
              @click="revokeShare"
              class="inline-flex items-center gap-1 rounded-lg border border-rose-200 dark:border-rose-900 px-2.5 py-1.5 text-xs text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/50 cursor-pointer"
            >
              <Trash2 class="h-3.5 w-3.5" />
              撤销分享
            </button>
          </div>
        </div>

        <button
          v-else
          type="button"
          :disabled="saving"
          @click="saveShare(false)"
          class="w-full rounded-xl bg-blue-600 py-2.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50 cursor-pointer"
        >
          {{ saving ? '生成中...' : '生成只读外链' }}
        </button>
      </div>
    </div>
  </div>
</template>
