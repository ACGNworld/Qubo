<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useRoute } from 'vue-router';
import {
  Sun,
  Moon,
  Lock,
  Download,
  Folder,
  File as FileIcon,
  Image as ImageIcon,
  Film,
  Music,
  FileText,
  ChevronRight,
  Eye,
  HardDrive,
} from 'lucide-vue-next';
import DrivePreviewModal, { type PreviewableFile } from '@/components/DrivePreviewModal.vue';
import { api, ApiError } from '@/api/client';
import { useSettingsStore } from '@/stores/settings';
import type {
  DriveBreadcrumb,
  PublicDriveItem,
  PublicDriveListResponse,
  PublicDriveShare,
} from '@/types/api';
import {
  formatBytes,
  isPreviewableAudio,
  isPreviewableImage,
  isPreviewablePdf,
  isPreviewableVideo,
  publicDriveFileContentUrl,
} from '@/utils/drive';

const route = useRoute();
const settingsStore = useSettingsStore();

const token = computed(() => String(route.params.token ?? ''));
const share = ref<PublicDriveShare | null>(null);
const loading = ref(true);
const errorMsg = ref('');

// Extraction code verification
const passwordInput = ref('');
const verifyError = ref('');
const verifying = ref(false);
const accessToken = ref('');

// Folder browsing state
const folderItems = ref<PublicDriveItem[]>([]);
const folderBreadcrumbs = ref<DriveBreadcrumb[]>([]);
const folderLoading = ref(false);

// Preview modal
const previewOpen = ref(false);
const previewFile = ref<PreviewableFile | null>(null);

const zipDownloadUrl = computed(() => {
  const qs = accessToken.value ? `?access_token=${encodeURIComponent(accessToken.value)}` : '';
  return `/api/v1/public/drive-shares/${encodeURIComponent(token.value)}/download-zip${qs}`;
});

const folderSiblings = computed<PreviewableFile[]>(() =>
  folderItems.value
    .filter((i) => i.item_type === 'file')
    .map((i) => ({
      id: i.id,
      name: i.name,
      mime_type: i.mime_type,
      size: i.size,
      updated_at: i.updated_at,
    })),
);

async function loadFolderChildren(parentId?: string) {
  folderLoading.value = true;
  try {
    const sp = new URLSearchParams();
    if (parentId) sp.set('parent_id', parentId);
    if (accessToken.value) sp.set('access_token', accessToken.value);
    const qs = sp.toString();
    const res = await api.get<PublicDriveListResponse>(
      `/public/drive-shares/${encodeURIComponent(token.value)}/children${qs ? `?${qs}` : ''}`,
    );
    folderItems.value = res.items;
    folderBreadcrumbs.value = res.breadcrumbs;
  } finally {
    folderLoading.value = false;
  }
}

async function loadShare() {
  loading.value = true;
  errorMsg.value = '';
  try {
    const qs = accessToken.value ? `?access_token=${encodeURIComponent(accessToken.value)}` : '';
    share.value = await api.get<PublicDriveShare>(
      `/public/drive-shares/${encodeURIComponent(token.value)}${qs}`,
    );
    if (share.value.verified && share.value.item_type === 'folder') {
      await loadFolderChildren();
    }
  } catch (err) {
    errorMsg.value = err instanceof ApiError ? err.message : '分享链接不存在或已失效';
  } finally {
    loading.value = false;
  }
}

onMounted(() => {
  const saved = sessionStorage.getItem(`drive_share_token_${token.value}`);
  if (saved) accessToken.value = saved;
  void loadShare();
});

async function handleVerify() {
  verifyError.value = '';
  verifying.value = true;
  try {
    const res = await api.post<{ ok: boolean; access_token: string }>(
      `/public/drive-shares/${encodeURIComponent(token.value)}/verify`,
      { password: passwordInput.value.trim() },
    );
    accessToken.value = res.access_token;
    sessionStorage.setItem(`drive_share_token_${token.value}`, res.access_token);
    await loadShare();
  } catch (err) {
    verifyError.value = err instanceof ApiError ? err.message : '提取码验证失败';
  } finally {
    verifying.value = false;
  }
}

function openFilePreview(item: PreviewableFile) {
  previewFile.value = item;
  previewOpen.value = true;
}

function getIcon(item: Pick<PublicDriveItem, 'item_type' | 'mime_type' | 'name'>) {
  if (item.item_type === 'folder') return Folder;
  if (isPreviewableImage(item.mime_type, item.name)) return ImageIcon;
  if (isPreviewableVideo(item.mime_type, item.name)) return Film;
  if (isPreviewableAudio(item.mime_type, item.name)) return Music;
  if (isPreviewablePdf(item.mime_type, item.name)) return FileText;
  return FileIcon;
}
</script>

<template>
  <div class="min-h-dvh bg-slate-50 dark:bg-slate-950 text-slate-900 dark:text-slate-100">
    <header
      class="sticky top-0 z-20 border-b border-slate-200 dark:border-slate-800 bg-white/90 dark:bg-slate-900/90 backdrop-blur-xs"
    >
      <div class="mx-auto max-w-4xl px-4 py-3 flex items-center justify-between">
        <div class="flex items-center gap-2 text-sm font-semibold">
          <span class="flex h-7 w-7 items-center justify-center rounded-lg bg-blue-600 text-white text-xs font-bold">
            <HardDrive class="h-4 w-4" />
          </span>
          <span>MyTodo · 云盘外链分享</span>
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

    <main class="mx-auto max-w-4xl px-4 py-8">
      <div v-if="loading" class="py-16 text-center text-sm text-slate-400">正在加载分享内容...</div>

      <div
        v-else-if="errorMsg"
        class="rounded-2xl border border-rose-200 dark:border-rose-900 bg-white dark:bg-slate-900 p-8 text-center space-y-2"
      >
        <p class="text-base font-medium text-rose-600">{{ errorMsg }}</p>
        <p class="text-xs text-slate-400">链接可能已被分享者撤销、过期，或源文件已被删除。</p>
      </div>

      <!-- Password Gate -->
      <div
        v-else-if="share && share.requires_password && !share.verified"
        class="mx-auto max-w-md rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-6 sm:p-8 shadow-sm space-y-5 text-center"
      >
        <div class="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-blue-50 dark:bg-blue-950/60 text-blue-600">
          <Lock class="h-6 w-6" />
        </div>
        <div class="space-y-1">
          <h1 class="text-base font-semibold break-all">{{ share.name }}</h1>
          <p class="text-xs text-slate-400">该分享受提取码保护，请输入提取码后查看</p>
        </div>

        <p v-if="verifyError" class="rounded-lg bg-rose-50 dark:bg-rose-950 px-3 py-2 text-xs text-rose-600">
          {{ verifyError }}
        </p>

        <form @submit.prevent="handleVerify" class="space-y-3">
          <input
            v-model="passwordInput"
            type="text"
            required
            placeholder="请输入提取码"
            class="w-full rounded-xl border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-4 py-2.5 text-center text-sm tracking-widest focus:outline-none focus:border-blue-500"
          />
          <button
            type="submit"
            :disabled="verifying"
            class="w-full rounded-xl bg-blue-600 py-2.5 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50 cursor-pointer"
          >
            {{ verifying ? '验证中...' : '提取文件' }}
          </button>
        </form>
      </div>

      <!-- Verified Single File Share -->
      <div
        v-else-if="share && share.item_type === 'file'"
        class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-6 sm:p-8 shadow-xs space-y-6"
      >
        <div class="flex flex-wrap items-start justify-between gap-4 border-b border-slate-100 dark:border-slate-800 pb-5">
          <div class="flex items-start gap-3 min-w-0">
            <div class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-blue-50 dark:bg-blue-950/60 text-blue-600">
              <component :is="getIcon(share)" class="h-6 w-6" />
            </div>
            <div class="min-w-0">
              <h1 class="text-lg font-bold break-all">{{ share.name }}</h1>
              <p class="text-xs text-slate-400 mt-1">
                {{ formatBytes(share.size) }}
                · 下载 {{ share.download_count }} 次
                <span v-if="share.expires_at">
                  · 有效期至 {{ new Date(share.expires_at).toLocaleString('zh-CN') }}
                </span>
              </p>
            </div>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            <button
              type="button"
              @click="
                openFilePreview({
                  id: share.item_id,
                  name: share.name,
                  mime_type: share.mime_type,
                  size: share.size,
                  updated_at: share.updated_at,
                })
              "
              class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 dark:border-slate-700 px-4 py-2 text-xs font-medium hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
            >
              <Eye class="h-4 w-4" />
              在线预览
            </button>
            <a
              :href="
                publicDriveFileContentUrl(share.share_token, share.item_id, {
                  disposition: 'attachment',
                  accessToken,
                })
              "
              :download="share.name"
              class="inline-flex items-center gap-1.5 rounded-xl bg-blue-600 px-4 py-2 text-xs font-medium text-white hover:bg-blue-700"
            >
              <Download class="h-4 w-4" />
              下载文件
            </a>
          </div>
        </div>

        <!-- Inline Quick Preview for Image / Video / Audio -->
        <div
          v-if="isPreviewableImage(share.mime_type, share.name)"
          class="flex justify-center bg-slate-50 dark:bg-slate-950 rounded-xl p-4"
        >
          <img
            :src="
              publicDriveFileContentUrl(share.share_token, share.item_id, {
                disposition: 'inline',
                accessToken,
              })
            "
            :alt="share.name"
            class="max-h-[60dvh] rounded-lg object-contain cursor-pointer"
            @click="
              openFilePreview({
                id: share.item_id,
                name: share.name,
                mime_type: share.mime_type,
                size: share.size,
              })
            "
          />
        </div>
        <video
          v-else-if="isPreviewableVideo(share.mime_type, share.name)"
          :src="
            publicDriveFileContentUrl(share.share_token, share.item_id, {
              disposition: 'inline',
              accessToken,
            })
          "
          controls
          playsinline
          class="w-full max-h-[60dvh] rounded-xl bg-black"
        />
        <audio
          v-else-if="isPreviewableAudio(share.mime_type, share.name)"
          :src="
            publicDriveFileContentUrl(share.share_token, share.item_id, {
              disposition: 'inline',
              accessToken,
            })
          "
          controls
          class="w-full"
        />
      </div>

      <!-- Verified Folder Share -->
      <div
        v-else-if="share && share.item_type === 'folder'"
        class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-xs overflow-hidden"
      >
        <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-100 dark:border-slate-800 px-5 py-4">
          <div class="space-y-1 min-w-0">
            <div class="flex items-center gap-2">
              <Folder class="h-5 w-5 text-amber-500 shrink-0" />
              <h1 class="text-base font-bold truncate">{{ share.name }}</h1>
            </div>
            <p class="text-xs text-slate-400">
              共享文件夹 · 下载 {{ share.download_count }} 次
              <span v-if="share.expires_at">
                · 有效期至 {{ new Date(share.expires_at).toLocaleString('zh-CN') }}
              </span>
            </p>
          </div>
          <a
            :href="zipDownloadUrl"
            class="inline-flex items-center gap-1.5 rounded-xl bg-blue-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-blue-700 shrink-0"
          >
            <Download class="h-3.5 w-3.5" />
            打包下载 ZIP
          </a>
        </div>

        <!-- Folder Breadcrumbs -->
        <div class="flex items-center gap-1 overflow-x-auto border-b border-slate-100 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 px-5 py-2.5 text-xs">
          <template v-for="(bc, idx) in folderBreadcrumbs" :key="bc.id">
            <ChevronRight v-if="idx > 0" class="h-3.5 w-3.5 text-slate-400 shrink-0" />
            <button
              type="button"
              @click="loadFolderChildren(bc.id)"
              class="rounded px-1.5 py-0.5 font-medium hover:bg-slate-200/70 dark:hover:bg-slate-800 cursor-pointer"
            >
              {{ bc.name }}
            </button>
          </template>
        </div>

        <div v-if="folderLoading" class="p-10 text-center text-xs text-slate-400">加载目录中...</div>
        <div v-else-if="folderItems.length === 0" class="p-10 text-center text-xs text-slate-400">
          该目录为空
        </div>
        <div v-else class="divide-y divide-slate-100 dark:divide-slate-800">
          <div
            v-for="item in folderItems"
            :key="item.id"
            class="flex items-center justify-between gap-3 px-5 py-3 text-sm hover:bg-blue-50/40 dark:hover:bg-slate-800/50"
          >
            <button
              type="button"
              @click="item.item_type === 'folder' ? loadFolderChildren(item.id) : openFilePreview(item)"
              class="flex items-center gap-2.5 min-w-0 flex-1 text-left cursor-pointer"
            >
              <component
                :is="getIcon(item)"
                class="h-4.5 w-4.5 shrink-0"
                :class="item.item_type === 'folder' ? 'text-amber-500' : 'text-blue-500'"
              />
              <span class="truncate font-medium">{{ item.name }}</span>
            </button>

            <div class="flex items-center gap-3 shrink-0 text-xs text-slate-400">
              <span>{{ item.item_type === 'folder' ? '文件夹' : formatBytes(item.size) }}</span>
              <a
                v-if="item.item_type === 'file'"
                :href="
                  publicDriveFileContentUrl(share.share_token, item.id, {
                    disposition: 'attachment',
                    accessToken,
                  })
                "
                :download="item.name"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
              >
                <Download class="h-3.5 w-3.5" />
                下载
              </a>
            </div>
          </div>
        </div>
      </div>
    </main>

    <DrivePreviewModal
      :open="previewOpen"
      :file="previewFile"
      :siblings="share?.item_type === 'folder' ? folderSiblings : undefined"
      :public-share-token="token"
      :public-access-token="accessToken"
      @close="previewOpen = false"
      @select="(f) => (previewFile = f)"
    />
  </div>
</template>
