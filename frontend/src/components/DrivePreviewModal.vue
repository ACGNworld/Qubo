<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  X,
  Download,
  ExternalLink,
  ZoomIn,
  ZoomOut,
  RotateCw,
  ChevronLeft,
  ChevronRight,
  File as FileIcon,
  Share2,
  Code2,
  Eye,
} from 'lucide-vue-next';
import hljs from 'highlight.js/lib/common';
import MarkdownPreview from '@/components/MarkdownPreview.vue';
import { getStoredToken } from '@/api/client';
import {
  driveFileContentUrl,
  formatBytes,
  isMarkdownFile,
  isPreviewableAudio,
  isPreviewableImage,
  isPreviewablePdf,
  isPreviewableText,
  isPreviewableVideo,
  publicDriveFileContentUrl,
} from '@/utils/drive';

export interface PreviewableFile {
  id: string;
  name: string;
  mime_type: string;
  size: number;
  updated_at?: number;
}

const props = defineProps<{
  open: boolean;
  file: PreviewableFile | null;
  siblings?: PreviewableFile[];
  publicShareToken?: string;
  publicAccessToken?: string;
  allowShare?: boolean;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'select', file: PreviewableFile): void;
  (e: 'share', file: PreviewableFile): void;
}>();

const zoom = ref(1);
const rotation = ref(0);
const textContent = ref('');
const textTruncated = ref(false);
const textLoading = ref(false);
const textError = ref('');
const mdRenderMode = ref<'rendered' | 'raw'>('rendered');

const isImage = computed(() =>
  props.file ? isPreviewableImage(props.file.mime_type, props.file.name) : false,
);
const isPdf = computed(() =>
  props.file ? isPreviewablePdf(props.file.mime_type, props.file.name) : false,
);
const isVideo = computed(() =>
  props.file ? isPreviewableVideo(props.file.mime_type, props.file.name) : false,
);
const isAudio = computed(() =>
  props.file ? isPreviewableAudio(props.file.mime_type, props.file.name) : false,
);
const isText = computed(() =>
  props.file ? isPreviewableText(props.file.mime_type, props.file.name) : false,
);
const isMarkdown = computed(() => (props.file ? isMarkdownFile(props.file.name) : false));

const inlineUrl = computed(() => {
  if (!props.file) return '';
  if (props.publicShareToken) {
    return publicDriveFileContentUrl(props.publicShareToken, props.file.id, {
      disposition: 'inline',
      accessToken: props.publicAccessToken,
    });
  }
  return driveFileContentUrl(props.file.id, { disposition: 'inline' });
});

const downloadUrl = computed(() => {
  if (!props.file) return '';
  if (props.publicShareToken) {
    return publicDriveFileContentUrl(props.publicShareToken, props.file.id, {
      disposition: 'attachment',
      accessToken: props.publicAccessToken,
    });
  }
  return driveFileContentUrl(props.file.id, { disposition: 'attachment' });
});

const textPreviewUrl = computed(() => {
  if (!props.file) return '';
  if (props.publicShareToken) {
    return publicDriveFileContentUrl(props.publicShareToken, props.file.id, {
      preview: 'text',
      accessToken: props.publicAccessToken,
    });
  }
  return driveFileContentUrl(props.file.id, { preview: 'text' });
});

const highlightedCodeHtml = computed(() => {
  if (!textContent.value) return '';
  try {
    return hljs.highlightAuto(textContent.value).value;
  } catch {
    return textContent.value
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;');
  }
});

const currentIdx = computed(() => {
  if (!props.file || !props.siblings?.length) return -1;
  return props.siblings.findIndex((s) => s.id === props.file?.id);
});

const hasPrev = computed(() => currentIdx.value > 0);
const hasNext = computed(
  () => currentIdx.value >= 0 && props.siblings && currentIdx.value < props.siblings.length - 1,
);

function goPrev() {
  if (hasPrev.value && props.siblings) {
    emit('select', props.siblings[currentIdx.value - 1]);
  }
}

function goNext() {
  if (hasNext.value && props.siblings) {
    emit('select', props.siblings[currentIdx.value + 1]);
  }
}

async function loadTextPreview() {
  if (!props.open || !props.file || !isText.value) return;
  textLoading.value = true;
  textError.value = '';
  textContent.value = '';
  textTruncated.value = false;
  try {
    const headers: HeadersInit = {};
    if (!props.publicShareToken) {
      const token = getStoredToken();
      if (token) headers.Authorization = `Bearer ${token}`;
    } else if (props.publicAccessToken) {
      headers['X-Share-Access-Token'] = props.publicAccessToken;
    }
    const resp = await fetch(textPreviewUrl.value, { headers, credentials: 'include' });
    if (!resp.ok) {
      throw new Error(`无法加载文本预览 (${resp.status})`);
    }
    textTruncated.value = resp.headers.get('X-Preview-Truncated') === 'true';
    textContent.value = await resp.text();
  } catch (err) {
    textError.value = err instanceof Error ? err.message : '加载文本预览失败';
  } finally {
    textLoading.value = false;
  }
}

watch(
  () => [props.open, props.file?.id],
  () => {
    zoom.value = 1;
    rotation.value = 0;
    mdRenderMode.value = 'rendered';
    if (props.open && props.file && isText.value) {
      void loadTextPreview();
    }
  },
  { immediate: true },
);

function handleKeydown(e: KeyboardEvent) {
  if (!props.open) return;
  if (e.key === 'Escape') {
    emit('close');
  } else if (e.key === 'ArrowLeft') {
    goPrev();
  } else if (e.key === 'ArrowRight') {
    goNext();
  }
}

onMounted(() => window.addEventListener('keydown', handleKeydown));
onBeforeUnmount(() => window.removeEventListener('keydown', handleKeydown));
</script>

<template>
  <div
    v-if="open && file"
    class="fixed inset-0 z-50 flex flex-col bg-slate-950/85 backdrop-blur-xs text-white"
    @click.self="emit('close')"
  >
    <!-- Header Toolbar -->
    <header
      class="flex items-center justify-between gap-3 border-b border-white/10 bg-slate-900/90 px-4 py-3 shrink-0"
    >
      <div class="min-w-0 flex-1">
        <div class="truncate text-sm font-medium">{{ file.name }}</div>
        <div class="text-[11px] text-slate-400">
          {{ formatBytes(file.size) }}
          <span v-if="file.mime_type"> · {{ file.mime_type }}</span>
        </div>
      </div>

      <div class="flex items-center gap-1.5 shrink-0">
        <!-- Image Controls -->
        <template v-if="isImage">
          <button
            type="button"
            @click="zoom = Math.max(0.25, +(zoom - 0.25).toFixed(2))"
            class="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white cursor-pointer"
            title="缩小"
          >
            <ZoomOut class="h-4 w-4" />
          </button>
          <span class="text-xs text-slate-300 w-10 text-center">{{ Math.round(zoom * 100) }}%</span>
          <button
            type="button"
            @click="zoom = Math.min(4, +(zoom + 0.25).toFixed(2))"
            class="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white cursor-pointer"
            title="放大"
          >
            <ZoomIn class="h-4 w-4" />
          </button>
          <button
            type="button"
            @click="rotation = (rotation + 90) % 360"
            class="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white cursor-pointer"
            title="旋转 90°"
          >
            <RotateCw class="h-4 w-4" />
          </button>
        </template>

        <!-- Markdown Mode Toggle -->
        <button
          v-if="isText && isMarkdown"
          type="button"
          @click="mdRenderMode = mdRenderMode === 'rendered' ? 'raw' : 'rendered'"
          class="inline-flex items-center gap-1 rounded-lg border border-white/15 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-white/10 cursor-pointer"
        >
          <Code2 v-if="mdRenderMode === 'rendered'" class="h-3.5 w-3.5" />
          <Eye v-else class="h-3.5 w-3.5" />
          <span>{{ mdRenderMode === 'rendered' ? '源码' : '渲染' }}</span>
        </button>

        <button
          v-if="allowShare"
          type="button"
          @click="emit('share', file)"
          class="inline-flex items-center gap-1 rounded-lg border border-white/15 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-white/10 cursor-pointer"
        >
          <Share2 class="h-3.5 w-3.5" />
          <span class="hidden sm:inline">分享</span>
        </button>

        <a
          v-if="isPdf || isImage"
          :href="inlineUrl"
          target="_blank"
          rel="noopener"
          class="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white"
          title="新标签打开"
        >
          <ExternalLink class="h-4 w-4" />
        </a>

        <a
          :href="downloadUrl"
          :download="file.name"
          class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-500"
        >
          <Download class="h-3.5 w-3.5" />
          <span>下载</span>
        </a>

        <button
          type="button"
          @click="emit('close')"
          class="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white cursor-pointer"
          title="关闭 (Esc)"
        >
          <X class="h-4.5 w-4.5" />
        </button>
      </div>
    </header>

    <!-- Body -->
    <div class="relative flex-1 min-h-0 flex items-center justify-center overflow-hidden p-4">
      <!-- Prev / Next buttons -->
      <button
        v-if="hasPrev"
        type="button"
        @click="goPrev"
        class="absolute left-3 top-1/2 -translate-y-1/2 z-10 rounded-full bg-slate-900/80 border border-white/15 p-2.5 text-white hover:bg-slate-800 cursor-pointer"
        title="上一个 (←)"
      >
        <ChevronLeft class="h-5 w-5" />
      </button>
      <button
        v-if="hasNext"
        type="button"
        @click="goNext"
        class="absolute right-3 top-1/2 -translate-y-1/2 z-10 rounded-full bg-slate-900/80 border border-white/15 p-2.5 text-white hover:bg-slate-800 cursor-pointer"
        title="下一个 (→)"
      >
        <ChevronRight class="h-5 w-5" />
      </button>

      <!-- Image Preview -->
      <div
        v-if="isImage"
        class="h-full w-full flex items-center justify-center overflow-auto"
        @click.self="emit('close')"
      >
        <img
          :src="inlineUrl"
          :alt="file.name"
          class="max-h-full max-w-full object-contain transition-transform duration-150 select-none rounded shadow-2xl"
          :style="{ transform: `scale(${zoom}) rotate(${rotation}deg)` }"
        />
      </div>

      <!-- PDF Preview -->
      <iframe
        v-else-if="isPdf"
        :src="inlineUrl"
        class="h-full w-full max-w-5xl rounded-xl border border-white/10 bg-white"
        :title="file.name"
      />

      <!-- Video Preview -->
      <video
        v-else-if="isVideo"
        :key="inlineUrl"
        :src="inlineUrl"
        controls
        playsinline
        class="max-h-full max-w-5xl w-full rounded-xl bg-black shadow-2xl"
      />

      <!-- Audio Preview -->
      <div
        v-else-if="isAudio"
        class="w-full max-w-lg rounded-2xl border border-white/15 bg-slate-900 p-6 space-y-4 text-center"
      >
        <div class="mx-auto flex h-14 w-14 items-center justify-center rounded-2xl bg-blue-600/20 text-blue-400">
          <FileIcon class="h-7 w-7" />
        </div>
        <div class="text-sm font-medium break-all">{{ file.name }}</div>
        <audio :key="inlineUrl" :src="inlineUrl" controls class="w-full" />
      </div>

      <!-- Text / Code / Markdown Preview -->
      <div
        v-else-if="isText"
        class="h-full w-full max-w-4xl flex flex-col rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100 overflow-hidden shadow-2xl"
      >
        <div
          v-if="textTruncated"
          class="bg-amber-50 dark:bg-amber-950/60 border-b border-amber-200 dark:border-amber-900 px-4 py-2 text-xs text-amber-800 dark:text-amber-300"
        >
          文件超过 2 MB，当前仅预览前 2 MB 内容，请下载查看完整文件。
        </div>
        <div v-if="textLoading" class="flex-1 flex items-center justify-center text-sm text-slate-400">
          正在加载文本内容...
        </div>
        <div v-else-if="textError" class="flex-1 flex items-center justify-center text-sm text-rose-500">
          {{ textError }}
        </div>
        <div v-else class="flex-1 overflow-auto p-5">
          <MarkdownPreview v-if="isMarkdown && mdRenderMode === 'rendered'" :content="textContent" />
          <pre
            v-else
            class="text-xs sm:text-sm font-mono leading-relaxed whitespace-pre-wrap break-words"
          ><code class="hljs bg-transparent p-0" v-html="highlightedCodeHtml" /></pre>
        </div>
      </div>

      <!-- Fallback Non-Previewable Card -->
      <div
        v-else
        class="w-full max-w-md rounded-2xl border border-white/15 bg-slate-900 p-8 text-center space-y-4"
      >
        <div class="mx-auto flex h-14 w-14 items-center justify-center rounded-2xl bg-white/10 text-slate-300">
          <FileIcon class="h-7 w-7" />
        </div>
        <div class="space-y-1">
          <p class="text-sm font-medium break-all">{{ file.name }}</p>
          <p class="text-xs text-slate-400">
            {{ formatBytes(file.size) }} · 暂不支持在线预览此格式
          </p>
        </div>
        <a
          :href="downloadUrl"
          :download="file.name"
          class="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-xs font-medium text-white hover:bg-blue-500"
        >
          <Download class="h-4 w-4" />
          下载文件
        </a>
      </div>
    </div>
  </div>
</template>
