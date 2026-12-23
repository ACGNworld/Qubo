<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import {
  Folder,
  FolderPlus,
  Upload,
  Search,
  LayoutGrid,
  List,
  Download,
  Share2,
  Trash2,
  Pencil,
  FolderInput,
  Info,
  X,
  ChevronRight,
  Home,
  HardDrive,
  Image as ImageIcon,
  FileText,
  Film,
  Music,
  FileArchive,
  File as FileIcon,
  Link2,
  RotateCcw,
  CheckSquare,
  Menu,
  Lock,
  Copy,
  Check,
  Eye,
} from 'lucide-vue-next';
import AppShell from '@/components/AppShell.vue';
import DrivePreviewModal, { type PreviewableFile } from '@/components/DrivePreviewModal.vue';
import DriveShareModal from '@/components/DriveShareModal.vue';
import { api, ApiError } from '@/api/client';
import { useDriveStore } from '@/stores/drive';
import type {
  DriveFolderTreeNode,
  DriveItem,
  DriveItemDetail,
  DriveShare,
  TrashItem,
} from '@/types/api';
import {
  downloadBlobPost,
  driveFileContentUrl,
  formatBytes,
  isPreviewableAudio,
  isPreviewableImage,
  isPreviewablePdf,
  isPreviewableVideo,
} from '@/utils/drive';

type SidebarSection = 'all' | 'image' | 'document' | 'media' | 'archive' | 'shares' | 'trash';

const route = useRoute();
const router = useRouter();
const drive = useDriveStore();

const activeSection = ref<SidebarSection>('all');
const currentParentId = ref<string | null>(null);
const searchInput = ref('');
const viewMode = ref<'list' | 'grid'>('list');
const sortBy = ref<'name' | 'size' | 'updated_at'>('name');
const sortOrder = ref<'asc' | 'desc'>('asc');

const selectedIds = ref<Set<string>>(new Set());
const dragOver = ref(false);
const mobileSidebarOpen = ref(false);
const errorBanner = ref('');
const toastMsg = ref('');

// Modals & Drawers
const previewOpen = ref(false);
const previewFile = ref<PreviewableFile | null>(null);

const shareModalOpen = ref(false);
const shareTarget = ref<Pick<DriveItem, 'id' | 'name' | 'item_type'> | null>(null);

const moveModalOpen = ref(false);
const moveTargetIds = ref<string[]>([]);
const moveDestinationId = ref<string | null>(null);

const detailOpen = ref(false);
const detailLoading = ref(false);
const detailData = ref<DriveItemDetail | null>(null);

// Trash items (when viewing cloud drive trash section)
const driveTrashItems = ref<TrashItem[]>([]);
const trashLoading = ref(false);
const copiedShareId = ref('');

const uploadInputRef = ref<HTMLInputElement | null>(null);

let toastTimer: ReturnType<typeof setTimeout> | null = null;
function showToast(msg: string) {
  toastMsg.value = msg;
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    toastMsg.value = '';
  }, 2600);
}

const quotaPercent = computed(() => {
  if (!drive.quota || drive.quota.quota_bytes <= 0) return 0;
  return Math.min(100, Math.round((drive.quota.used_bytes / drive.quota.quota_bytes) * 100));
});

interface FolderTreeOption {
  id: string;
  name: string;
  depth: number;
}

const flattenedFolderTree = computed<FolderTreeOption[]>(() => {
  const byParent = new Map<string | null, DriveFolderTreeNode[]>();
  for (const node of drive.folderTree) {
    const key = node.parent_id ?? null;
    const list = byParent.get(key) ?? [];
    list.push(node);
    byParent.set(key, list);
  }
  const result: FolderTreeOption[] = [];
  function walk(parentId: string | null, depth: number) {
    const children = byParent.get(parentId) ?? [];
    for (const child of children) {
      result.push({ id: child.id, name: child.name, depth });
      walk(child.id, depth + 1);
    }
  }
  walk(null, 0);
  return result;
});

const previewableSiblings = computed<PreviewableFile[]>(() =>
  drive.items
    .filter((x) => x.item_type === 'file')
    .map((x) => ({
      id: x.id,
      name: x.name,
      mime_type: x.mime_type,
      size: x.size,
      updated_at: x.updated_at,
    })),
);

const allSelected = computed(
  () => drive.items.length > 0 && drive.items.every((item) => selectedIds.value.has(item.id)),
);

async function refreshCurrentView() {
  errorBanner.value = '';
  selectedIds.value = new Set();
  try {
    if (activeSection.value === 'shares') {
      await drive.fetchShares();
      return;
    }
    if (activeSection.value === 'trash') {
      trashLoading.value = true;
      try {
        const allTrash = await api.get<TrashItem[]>('/trash');
        driveTrashItems.value = allTrash.filter((t) => t.entity_type === 'drive');
      } finally {
        trashLoading.value = false;
      }
      return;
    }
    await drive.fetchItems({
      parent_id: activeSection.value === 'all' && !searchInput.value.trim() ? currentParentId.value : null,
      category: activeSection.value !== 'all' ? activeSection.value : undefined,
      q: searchInput.value.trim() || undefined,
      sort: sortBy.value,
      order: sortOrder.value,
    });
  } catch (err) {
    errorBanner.value = err instanceof ApiError ? err.message : '加载云盘内容失败';
  }
}

async function initFromRoute() {
  const tab = String(route.query.tab ?? '');
  if (tab === 'shares' || tab === 'trash') {
    activeSection.value = tab;
  } else {
    activeSection.value = 'all';
  }
  const folder = typeof route.query.folder === 'string' && route.query.folder ? route.query.folder : null;
  currentParentId.value = folder;

  await Promise.all([drive.fetchQuota(), drive.fetchFolderTree(), refreshCurrentView()]);

  const previewId = typeof route.query.preview === 'string' ? route.query.preview : '';
  if (previewId) {
    const found = drive.items.find((x) => x.id === previewId && x.item_type === 'file');
    if (found) {
      openPreview(found);
    } else {
      try {
        const detail = await api.get<DriveItemDetail>(`/drive/items/${previewId}`);
        if (detail.item.item_type === 'file') {
          openPreview(detail.item);
        }
      } catch {
        // ignore missing preview target
      }
    }
  }
}

onMounted(() => {
  void initFromRoute();
});

watch(
  () => [route.query.folder, route.query.preview, route.query.tab],
  () => {
    if (route.path === '/drive') {
      void initFromRoute();
    }
  },
);

let searchTimer: ReturnType<typeof setTimeout> | null = null;
watch(searchInput, () => {
  if (activeSection.value === 'shares' || activeSection.value === 'trash') return;
  if (searchTimer) clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    void refreshCurrentView();
  }, 220);
});

watch([sortBy, sortOrder], () => {
  if (activeSection.value !== 'shares' && activeSection.value !== 'trash') {
    void refreshCurrentView();
  }
});

function selectSection(section: SidebarSection) {
  activeSection.value = section;
  mobileSidebarOpen.value = false;
  if (section === 'all') {
    currentParentId.value = null;
    searchInput.value = '';
  }
  void refreshCurrentView();
}

function enterFolder(folderId: string | null) {
  activeSection.value = 'all';
  searchInput.value = '';
  currentParentId.value = folderId;
  mobileSidebarOpen.value = false;
  void refreshCurrentView();
}

function toggleSelectAll() {
  if (allSelected.value) {
    selectedIds.value = new Set();
  } else {
    selectedIds.value = new Set(drive.items.map((x) => x.id));
  }
}

function toggleItemSelect(id: string) {
  const next = new Set(selectedIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  selectedIds.value = next;
}

function openPreview(item: DriveItem) {
  previewFile.value = {
    id: item.id,
    name: item.name,
    mime_type: item.mime_type,
    size: item.size,
    updated_at: item.updated_at,
  };
  previewOpen.value = true;
}

function handleItemOpen(item: DriveItem) {
  if (item.item_type === 'folder') {
    enterFolder(item.id);
  } else {
    openPreview(item);
  }
}

async function handleCreateFolder() {
  const name = window.prompt('请输入新建文件夹名称：');
  if (!name?.trim()) return;
  errorBanner.value = '';
  try {
    await drive.createFolder(name.trim(), activeSection.value === 'all' ? currentParentId.value : null);
    await refreshCurrentView();
    showToast(`已创建文件夹「${name.trim()}」`);
  } catch (err) {
    errorBanner.value = err instanceof ApiError ? err.message : '创建文件夹失败';
  }
}

async function handleRename(item: DriveItem) {
  const name = window.prompt('请输入新名称：', item.name);
  if (!name?.trim() || name.trim() === item.name) return;
  errorBanner.value = '';
  try {
    await drive.renameItem(item.id, name.trim());
    showToast('重命名成功');
  } catch (err) {
    errorBanner.value = err instanceof ApiError ? err.message : '重命名失败';
  }
}

function openMoveModal(ids: string[]) {
  moveTargetIds.value = ids;
  moveDestinationId.value = currentParentId.value;
  moveModalOpen.value = true;
}

async function confirmMove() {
  errorBanner.value = '';
  try {
    await drive.moveItems(moveTargetIds.value, moveDestinationId.value);
    moveModalOpen.value = false;
    await refreshCurrentView();
    showToast(`已移动 ${moveTargetIds.value.length} 项`);
  } catch (err) {
    errorBanner.value = err instanceof ApiError ? err.message : '移动失败';
  }
}

async function handleDelete(ids: string[], label?: string) {
  const confirmMsg =
    ids.length === 1
      ? `确定将「${label ?? '此项目'}」移入回收站吗？`
      : `确定将选中的 ${ids.length} 个项目移入回收站吗？`;
  if (!window.confirm(confirmMsg)) return;
  errorBanner.value = '';
  try {
    await drive.deleteItems(ids);
    selectedIds.value = new Set();
    if (detailOpen.value && detailData.value && ids.includes(detailData.value.item.id)) {
      detailOpen.value = false;
    }
    showToast('已移入回收站');
  } catch (err) {
    errorBanner.value = err instanceof ApiError ? err.message : '删除失败';
  }
}

async function handleBatchDownload() {
  const ids = Array.from(selectedIds.value);
  if (ids.length === 0) return;
  errorBanner.value = '';
  try {
    showToast('正在打包 ZIP，请稍候...');
    await downloadBlobPost(
      '/drive/items/batch/download',
      { ids },
      `drive-files-${new Date().toISOString().slice(0, 10)}.zip`,
    );
  } catch (err) {
    errorBanner.value = err instanceof Error ? err.message : '打包下载失败';
  }
}

function handleUploadSelect(e: Event) {
  const input = e.target as HTMLInputElement;
  if (!input.files || input.files.length === 0) return;
  const targetParent = activeSection.value === 'all' ? currentParentId.value : null;
  void drive.uploadFiles(input.files, targetParent, () => refreshCurrentView());
  input.value = '';
}

function handleDrop(e: DragEvent) {
  dragOver.value = false;
  const files = e.dataTransfer?.files;
  if (!files || files.length === 0) return;
  if (activeSection.value === 'shares' || activeSection.value === 'trash') {
    activeSection.value = 'all';
    currentParentId.value = null;
  }
  void drive.uploadFiles(files, currentParentId.value, () => refreshCurrentView());
}

function openShareModal(item: Pick<DriveItem, 'id' | 'name' | 'item_type'>) {
  shareTarget.value = item;
  shareModalOpen.value = true;
}

async function openDetailDrawer(item: DriveItem) {
  detailOpen.value = true;
  detailLoading.value = true;
  detailData.value = null;
  try {
    detailData.value = await api.get<DriveItemDetail>(`/drive/items/${item.id}`);
  } catch (err) {
    errorBanner.value = err instanceof ApiError ? err.message : '加载详情失败';
    detailOpen.value = false;
  } finally {
    detailLoading.value = false;
  }
}

async function copyShareLink(share: DriveShare) {
  const url = `${window.location.origin}/drive-share/${share.share_token}`;
  try {
    await navigator.clipboard.writeText(url);
    copiedShareId.value = share.id;
    setTimeout(() => {
      copiedShareId.value = '';
    }, 1800);
  } catch {
    // ignore
  }
}

async function revokeShareFromList(share: DriveShare) {
  if (!window.confirm(`确定撤销「${share.item_name}」的分享吗？`)) return;
  await api.delete(`/drive/items/${share.item_id}/share`);
  await drive.fetchShares();
  showToast('已撤销分享');
}

async function restoreTrashItem(item: TrashItem) {
  await api.post('/trash/restore', { entity_type: 'drive', id: item.id });
  driveTrashItems.value = driveTrashItems.value.filter((x) => x.id !== item.id);
  await Promise.all([drive.fetchQuota(), drive.fetchFolderTree()]);
  showToast(`已还原「${item.title}」`);
}

async function purgeTrashItem(item: TrashItem) {
  if (!window.confirm(`确定彻底删除「${item.title}」并释放磁盘空间吗？此操作不可恢复！`)) return;
  await api.delete(`/trash/drive/${item.id}`);
  driveTrashItems.value = driveTrashItems.value.filter((x) => x.id !== item.id);
  await drive.fetchQuota();
  showToast('已彻底删除');
}

function getFileIcon(item: Pick<DriveItem, 'item_type' | 'mime_type' | 'name'>) {
  if (item.item_type === 'folder') return Folder;
  if (isPreviewableImage(item.mime_type, item.name)) return ImageIcon;
  if (isPreviewableVideo(item.mime_type, item.name)) return Film;
  if (isPreviewableAudio(item.mime_type, item.name)) return Music;
  if (isPreviewablePdf(item.mime_type, item.name) || item.mime_type.startsWith('text/')) {
    return FileText;
  }
  if (item.mime_type.includes('zip') || /\.(zip|tar|gz|7z|rar)$/i.test(item.name)) {
    return FileArchive;
  }
  return FileIcon;
}

function getFileIconColor(item: Pick<DriveItem, 'item_type' | 'mime_type' | 'name'>) {
  if (item.item_type === 'folder') return 'text-amber-500';
  if (isPreviewableImage(item.mime_type, item.name)) return 'text-emerald-500';
  if (isPreviewableVideo(item.mime_type, item.name)) return 'text-violet-500';
  if (isPreviewableAudio(item.mime_type, item.name)) return 'text-pink-500';
  if (isPreviewablePdf(item.mime_type, item.name)) return 'text-rose-500';
  return 'text-blue-500';
}
</script>

<template>
  <AppShell>
    <div
      class="relative flex h-full w-full overflow-hidden bg-slate-50/50 dark:bg-slate-950"
      @dragover.prevent="dragOver = true"
      @dragleave.self="dragOver = false"
      @drop.prevent="handleDrop"
    >
      <!-- Drag & Drop Overlay -->
      <div
        v-if="dragOver"
        class="pointer-events-none fixed inset-0 z-40 flex items-center justify-center bg-blue-600/15 backdrop-blur-[1px] border-4 border-dashed border-blue-500 m-3 rounded-2xl"
      >
        <div class="rounded-2xl bg-white dark:bg-slate-900 px-8 py-6 shadow-2xl text-center space-y-2">
          <Upload class="mx-auto h-10 w-10 text-blue-600" />
          <p class="text-sm font-semibold">松开鼠标即可流式上传到当前目录</p>
        </div>
      </div>

      <!-- Mobile Sidebar Backdrop -->
      <div
        v-if="mobileSidebarOpen"
        class="fixed inset-0 z-30 bg-slate-900/40 md:hidden"
        @click="mobileSidebarOpen = false"
      />

      <!-- Drive Left Sidebar -->
      <aside
        class="fixed inset-y-0 left-0 z-40 w-64 shrink-0 flex flex-col border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 transition-transform md:static md:translate-x-0"
        :class="mobileSidebarOpen ? 'translate-x-0' : '-translate-x-full'"
      >
        <div class="flex items-center justify-between border-b border-slate-100 dark:border-slate-800 px-4 py-3.5">
          <div class="flex items-center gap-2 font-semibold text-sm">
            <HardDrive class="h-4.5 w-4.5 text-blue-600" />
            <span>文件云盘</span>
          </div>
          <button
            type="button"
            @click="mobileSidebarOpen = false"
            class="md:hidden rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <div class="flex-1 overflow-y-auto p-3 space-y-4">
          <!-- Primary Categories -->
          <div class="space-y-0.5 text-xs">
            <button
              v-for="nav in [
                { id: 'all', label: '全部文件', icon: HardDrive },
                { id: 'image', label: '图片', icon: ImageIcon },
                { id: 'document', label: '文档', icon: FileText },
                { id: 'media', label: '音视频', icon: Film },
                { id: 'archive', label: '压缩包', icon: FileArchive },
                { id: 'shares', label: '我的分享', icon: Share2 },
                { id: 'trash', label: '云盘回收站', icon: Trash2 },
              ]"
              :key="nav.id"
              type="button"
              @click="selectSection(nav.id as SidebarSection)"
              class="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 font-medium transition-colors cursor-pointer"
              :class="
                activeSection === nav.id
                  ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
            >
              <component :is="nav.icon" class="h-4 w-4 shrink-0" />
              <span>{{ nav.label }}</span>
            </button>
          </div>

          <!-- Folder Tree -->
          <div class="border-t border-slate-100 dark:border-slate-800 pt-3 space-y-1">
            <div class="flex items-center justify-between px-2 text-[11px] font-medium text-slate-400">
              <span>目录树</span>
              <button
                type="button"
                @click="handleCreateFolder"
                class="rounded p-0.5 hover:bg-slate-100 dark:hover:bg-slate-800 text-slate-500 cursor-pointer"
                title="新建文件夹"
              >
                <FolderPlus class="h-3.5 w-3.5" />
              </button>
            </div>

            <button
              type="button"
              @click="enterFolder(null)"
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-xs cursor-pointer"
              :class="
                activeSection === 'all' && currentParentId === null
                  ? 'bg-slate-100 dark:bg-slate-800 font-medium text-slate-900 dark:text-slate-100'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800/60'
              "
            >
              <Home class="h-3.5 w-3.5 text-slate-400 shrink-0" />
              <span class="truncate">根目录</span>
            </button>

            <button
              v-for="node in flattenedFolderTree"
              :key="node.id"
              type="button"
              @click="enterFolder(node.id)"
              class="flex w-full items-center gap-1.5 rounded-lg py-1.5 pr-2 text-xs cursor-pointer"
              :style="{ paddingLeft: `${12 + node.depth * 14}px` }"
              :class="
                activeSection === 'all' && currentParentId === node.id
                  ? 'bg-blue-50 dark:bg-blue-950/60 font-medium text-blue-700 dark:text-blue-300'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800/60'
              "
            >
              <Folder class="h-3.5 w-3.5 text-amber-500 shrink-0" />
              <span class="truncate">{{ node.name }}</span>
            </button>
          </div>
        </div>

        <!-- Storage Quota Card -->
        <div
          v-if="drive.quota"
          class="border-t border-slate-100 dark:border-slate-800 p-3.5 space-y-2 text-xs bg-slate-50/70 dark:bg-slate-900/70"
        >
          <div class="flex items-center justify-between text-[11px]">
            <span class="font-medium text-slate-600 dark:text-slate-300">存储空间</span>
            <span class="text-slate-500 dark:text-slate-400">
              {{ formatBytes(drive.quota.used_bytes) }} /
              {{ drive.quota.quota_bytes > 0 ? formatBytes(drive.quota.quota_bytes) : '不限' }}
            </span>
          </div>
          <div
            v-if="drive.quota.quota_bytes > 0"
            class="h-1.5 w-full rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden"
          >
            <div
              class="h-full rounded-full transition-all"
              :class="quotaPercent >= 90 ? 'bg-rose-500' : quotaPercent >= 75 ? 'bg-amber-500' : 'bg-blue-600'"
              :style="{ width: `${quotaPercent}%` }"
            />
          </div>
          <div class="flex items-center justify-between text-[11px] text-slate-400">
            <span>{{ drive.quota.file_count }} 文件 · {{ drive.quota.folder_count }} 文件夹</span>
            <button
              v-if="drive.quota.trash_bytes > 0"
              type="button"
              @click="selectSection('trash')"
              class="text-amber-600 dark:text-amber-400 hover:underline cursor-pointer"
            >
              回收站 {{ formatBytes(drive.quota.trash_bytes) }}
            </button>
          </div>
        </div>
      </aside>

      <!-- Main Panel -->
      <div class="flex-1 min-w-0 flex flex-col h-full overflow-hidden">
        <!-- Top Toolbar -->
        <header
          class="flex flex-wrap items-center justify-between gap-2.5 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-4 py-3 shrink-0"
        >
          <div class="flex items-center gap-2 min-w-0 flex-1">
            <button
              type="button"
              @click="mobileSidebarOpen = true"
              class="md:hidden rounded-lg p-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
            >
              <Menu class="h-4.5 w-4.5" />
            </button>

            <!-- Breadcrumbs or Section Title -->
            <div
              v-if="activeSection === 'all' && !searchInput.trim()"
              class="flex items-center gap-1 overflow-x-auto text-sm min-w-0"
            >
              <button
                type="button"
                @click="enterFolder(null)"
                class="inline-flex items-center gap-1 rounded-md px-2 py-1 font-medium hover:bg-slate-100 dark:hover:bg-slate-800 shrink-0 cursor-pointer"
              >
                <Home class="h-3.5 w-3.5 text-slate-400" />
                <span>全部文件</span>
              </button>
              <template v-for="bc in drive.breadcrumbs" :key="bc.id">
                <ChevronRight class="h-3.5 w-3.5 text-slate-400 shrink-0" />
                <button
                  type="button"
                  @click="enterFolder(bc.id)"
                  class="rounded-md px-2 py-1 font-medium hover:bg-slate-100 dark:hover:bg-slate-800 truncate max-w-[160px] cursor-pointer"
                >
                  {{ bc.name }}
                </button>
              </template>
            </div>
            <h1 v-else class="text-sm font-semibold truncate">
              {{
                activeSection === 'shares'
                  ? '我的外链分享'
                  : activeSection === 'trash'
                    ? '云盘回收站'
                    : searchInput.trim()
                      ? `搜索：${searchInput.trim()}`
                      : activeSection === 'image'
                        ? '图片'
                        : activeSection === 'document'
                          ? '文档'
                          : activeSection === 'media'
                            ? '音视频'
                            : '压缩包'
              }}
            </h1>
          </div>

          <div
            v-if="activeSection !== 'shares' && activeSection !== 'trash'"
            class="flex flex-wrap items-center gap-2"
          >
            <!-- Search box -->
            <div class="relative w-44 sm:w-56">
              <Search class="absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
              <input
                v-model="searchInput"
                type="text"
                placeholder="筛选云盘文件..."
                class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 pl-8 pr-2.5 py-1.5 text-xs focus:outline-none focus:border-blue-500"
              />
            </div>

            <!-- Sort -->
            <select
              v-model="sortBy"
              class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1.5 text-xs"
            >
              <option value="name">按名称</option>
              <option value="updated_at">按时间</option>
              <option value="size">按大小</option>
            </select>

            <!-- View toggle -->
            <div class="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 p-0.5">
              <button
                type="button"
                @click="viewMode = 'list'"
                class="rounded-md p-1.5 cursor-pointer"
                :class="viewMode === 'list' ? 'bg-blue-600 text-white' : 'text-slate-500'"
                title="列表视图"
              >
                <List class="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                @click="viewMode = 'grid'"
                class="rounded-md p-1.5 cursor-pointer"
                :class="viewMode === 'grid' ? 'bg-blue-600 text-white' : 'text-slate-500'"
                title="网格视图"
              >
                <LayoutGrid class="h-3.5 w-3.5" />
              </button>
            </div>

            <button
              type="button"
              @click="handleCreateFolder"
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
            >
              <FolderPlus class="h-3.5 w-3.5" />
              <span class="hidden sm:inline">新建文件夹</span>
            </button>

            <input ref="uploadInputRef" type="file" multiple class="hidden" @change="handleUploadSelect" />
            <button
              type="button"
              @click="uploadInputRef?.click()"
              class="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer"
            >
              <Upload class="h-3.5 w-3.5" />
              <span>上传</span>
            </button>
          </div>
        </header>

        <!-- Error / Toast Banners -->
        <div
          v-if="errorBanner"
          class="flex items-center justify-between bg-rose-50 dark:bg-rose-950/70 border-b border-rose-200 dark:border-rose-900 px-4 py-2 text-xs text-rose-700 dark:text-rose-300"
        >
          <span>{{ errorBanner }}</span>
          <button type="button" @click="errorBanner = ''" class="cursor-pointer">
            <X class="h-3.5 w-3.5" />
          </button>
        </div>

        <!-- Batch Action Bar -->
        <div
          v-if="selectedIds.size > 0 && activeSection !== 'shares' && activeSection !== 'trash'"
          class="flex flex-wrap items-center justify-between gap-2 border-b border-blue-200 dark:border-blue-900 bg-blue-50 dark:bg-blue-950/50 px-4 py-2 text-xs"
        >
          <span class="font-medium text-blue-800 dark:text-blue-200">
            已选择 {{ selectedIds.size }} 项
          </span>
          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              @click="openMoveModal(Array.from(selectedIds))"
              class="inline-flex items-center gap-1 rounded-lg bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 px-2.5 py-1 hover:bg-slate-50 cursor-pointer"
            >
              <FolderInput class="h-3.5 w-3.5" />
              移动到
            </button>
            <button
              type="button"
              @click="handleBatchDownload"
              class="inline-flex items-center gap-1 rounded-lg bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 px-2.5 py-1 hover:bg-slate-50 cursor-pointer"
            >
              <Download class="h-3.5 w-3.5" />
              打包下载 ZIP
            </button>
            <button
              type="button"
              @click="handleDelete(Array.from(selectedIds))"
              class="inline-flex items-center gap-1 rounded-lg bg-rose-600 px-2.5 py-1 text-white hover:bg-rose-700 cursor-pointer"
            >
              <Trash2 class="h-3.5 w-3.5" />
              移入回收站
            </button>
            <button
              type="button"
              @click="selectedIds = new Set()"
              class="text-slate-500 hover:text-slate-700 px-1.5 cursor-pointer"
            >
              取消
            </button>
          </div>
        </div>

        <!-- Main Scrollable Content -->
        <div class="flex-1 overflow-y-auto p-4">
          <!-- MY SHARES VIEW -->
          <template v-if="activeSection === 'shares'">
            <div
              v-if="drive.shares.length === 0"
              class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-12 text-center text-sm text-slate-400"
            >
              暂无已创建的云盘外链分享
            </div>
            <div
              v-else
              class="divide-y divide-slate-100 dark:divide-slate-800 rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden"
            >
              <div
                v-for="sh in drive.shares"
                :key="sh.id"
                class="flex flex-wrap items-center justify-between gap-3 px-4 py-3 text-xs"
              >
                <div class="flex items-center gap-3 min-w-0 flex-1">
                  <Folder v-if="sh.item_type === 'folder'" class="h-5 w-5 text-amber-500 shrink-0" />
                  <FileIcon v-else class="h-5 w-5 text-blue-500 shrink-0" />
                  <div class="min-w-0">
                    <div class="flex items-center gap-2">
                      <span class="font-medium text-sm text-slate-900 dark:text-slate-100 truncate">
                        {{ sh.item_name }}
                      </span>
                      <span
                        v-if="sh.has_password"
                        class="inline-flex items-center gap-0.5 rounded bg-amber-50 dark:bg-amber-950/60 px-1.5 py-0.5 text-[10px] text-amber-700 dark:text-amber-300"
                      >
                        <Lock class="h-2.5 w-2.5" />
                        提取码
                      </span>
                    </div>
                    <p class="text-[11px] text-slate-400 mt-0.5">
                      {{ sh.expires_at ? `过期：${new Date(sh.expires_at).toLocaleString('zh-CN')}` : '永久有效' }}
                      · 下载 {{ sh.download_count }} 次
                      <span v-if="sh.item_type === 'file'"> · {{ formatBytes(sh.item_size) }}</span>
                    </p>
                  </div>
                </div>
                <div class="flex items-center gap-2 shrink-0">
                  <button
                    type="button"
                    @click="copyShareLink(sh)"
                    class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
                  >
                    <Check v-if="copiedShareId === sh.id" class="h-3.5 w-3.5 text-emerald-600" />
                    <Copy v-else class="h-3.5 w-3.5" />
                    {{ copiedShareId === sh.id ? '已复制' : '复制链接' }}
                  </button>
                  <button
                    type="button"
                    @click="openShareModal({ id: sh.item_id, name: sh.item_name, item_type: sh.item_type })"
                    class="rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
                  >
                    设置
                  </button>
                  <button
                    type="button"
                    @click="revokeShareFromList(sh)"
                    class="rounded-lg border border-rose-200 dark:border-rose-900 px-2.5 py-1.5 text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/50 cursor-pointer"
                  >
                    撤销
                  </button>
                </div>
              </div>
            </div>
          </template>

          <!-- DRIVE TRASH VIEW -->
          <template v-else-if="activeSection === 'trash'">
            <div v-if="trashLoading" class="p-10 text-center text-xs text-slate-400">加载中...</div>
            <div
              v-else-if="driveTrashItems.length === 0"
              class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-12 text-center text-sm text-slate-400"
            >
              云盘回收站空空如也
            </div>
            <div
              v-else
              class="divide-y divide-slate-100 dark:divide-slate-800 rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden"
            >
              <div
                v-for="item in driveTrashItems"
                :key="item.id"
                class="flex flex-wrap items-center justify-between gap-3 px-4 py-3 text-xs"
              >
                <div class="flex items-center gap-3 min-w-0 flex-1">
                  <Folder v-if="item.item_type === 'folder'" class="h-5 w-5 text-amber-500 shrink-0" />
                  <FileIcon v-else class="h-5 w-5 text-slate-400 shrink-0" />
                  <div class="min-w-0">
                    <div class="font-medium text-sm truncate">{{ item.title }}</div>
                    <p class="text-[11px] text-slate-400 mt-0.5">
                      {{ item.item_type === 'folder' ? '文件夹' : formatBytes(item.size ?? 0) }}
                      · 删除于 {{ new Date(item.deleted_at).toLocaleString('zh-CN') }}
                    </p>
                  </div>
                </div>
                <div class="flex items-center gap-2 shrink-0">
                  <button
                    type="button"
                    @click="restoreTrashItem(item)"
                    class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
                  >
                    <RotateCcw class="h-3.5 w-3.5" />
                    还原
                  </button>
                  <button
                    type="button"
                    @click="purgeTrashItem(item)"
                    class="inline-flex items-center gap-1 rounded-lg border border-rose-200 dark:border-rose-900 px-2.5 py-1.5 text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/50 cursor-pointer"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                    彻底删除
                  </button>
                </div>
              </div>
            </div>
          </template>

          <!-- REGULAR FILES & FOLDERS VIEW -->
          <template v-else>
            <div v-if="drive.loading" class="p-12 text-center text-xs text-slate-400">加载中...</div>

            <div
              v-else-if="drive.items.length === 0"
              class="rounded-2xl border border-dashed border-slate-300 dark:border-slate-700 bg-white/80 dark:bg-slate-900/60 p-12 text-center space-y-3"
            >
              <Upload class="mx-auto h-10 w-10 text-slate-300 dark:text-slate-600" />
              <p class="text-sm text-slate-500">此目录为空，可点击上方按钮或直接将文件拖拽到此处上传</p>
              <p v-if="drive.quota" class="text-xs text-slate-400">
                单文件最大支持 {{ formatBytes(drive.quota.max_upload_bytes) }}
              </p>
            </div>

            <!-- LIST VIEW -->
            <div
              v-else-if="viewMode === 'list'"
              class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden"
            >
              <div
                class="grid grid-cols-[auto_1fr_90px_140px_auto] items-center gap-3 border-b border-slate-100 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 px-4 py-2.5 text-[11px] font-medium text-slate-500"
              >
                <input
                  type="checkbox"
                  :checked="allSelected"
                  @change="toggleSelectAll"
                  class="accent-blue-600 cursor-pointer"
                />
                <span>名称</span>
                <span class="hidden sm:block text-right">大小</span>
                <span class="hidden md:block text-right">修改时间</span>
                <span class="text-right">操作</span>
              </div>

              <div class="divide-y divide-slate-100 dark:divide-slate-800">
                <div
                  v-for="item in drive.items"
                  :key="item.id"
                  class="group grid grid-cols-[auto_1fr_auto] sm:grid-cols-[auto_1fr_90px_auto] md:grid-cols-[auto_1fr_90px_140px_auto] items-center gap-3 px-4 py-2.5 text-sm hover:bg-blue-50/40 dark:hover:bg-slate-800/50 transition-colors"
                  :class="selectedIds.has(item.id) ? 'bg-blue-50/70 dark:bg-blue-950/30' : ''"
                >
                  <input
                    type="checkbox"
                    :checked="selectedIds.has(item.id)"
                    @change="toggleItemSelect(item.id)"
                    class="accent-blue-600 cursor-pointer"
                  />

                  <button
                    type="button"
                    @click="handleItemOpen(item)"
                    class="flex items-center gap-2.5 min-w-0 text-left cursor-pointer"
                  >
                    <component
                      :is="getFileIcon(item)"
                      class="h-4.5 w-4.5 shrink-0"
                      :class="getFileIconColor(item)"
                    />
                    <span class="truncate font-medium text-slate-800 dark:text-slate-100">
                      {{ item.name }}
                    </span>
                    <span
                      v-if="item.has_share"
                      class="inline-flex items-center gap-0.5 rounded bg-blue-50 dark:bg-blue-950/70 px-1.5 py-0.5 text-[10px] text-blue-600 dark:text-blue-400 shrink-0"
                    >
                      <Link2 class="h-2.5 w-2.5" />
                      已分享
                    </span>
                  </button>

                  <span class="hidden sm:block text-right text-xs text-slate-400">
                    {{ item.item_type === 'folder' ? '—' : formatBytes(item.size) }}
                  </span>

                  <span class="hidden md:block text-right text-xs text-slate-400">
                    {{ new Date(item.updated_at).toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' }) }}
                  </span>

                  <div class="flex items-center justify-end gap-0.5 text-slate-400">
                    <a
                      v-if="item.item_type === 'file'"
                      :href="driveFileContentUrl(item.id, { disposition: 'attachment' })"
                      :download="item.name"
                      class="rounded-md p-1.5 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-blue-600"
                      title="下载"
                    >
                      <Download class="h-3.5 w-3.5" />
                    </a>
                    <button
                      type="button"
                      @click="openShareModal(item)"
                      class="rounded-md p-1.5 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-blue-600 cursor-pointer"
                      title="分享"
                    >
                      <Share2 class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      @click="handleRename(item)"
                      class="rounded-md p-1.5 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
                      title="重命名"
                    >
                      <Pencil class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      @click="openMoveModal([item.id])"
                      class="rounded-md p-1.5 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
                      title="移动"
                    >
                      <FolderInput class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      @click="openDetailDrawer(item)"
                      class="rounded-md p-1.5 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
                      title="详情与引用"
                    >
                      <Info class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      @click="handleDelete([item.id], item.name)"
                      class="rounded-md p-1.5 hover:bg-rose-50 dark:hover:bg-rose-950/60 hover:text-rose-600 cursor-pointer"
                      title="移入回收站"
                    >
                      <Trash2 class="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            </div>

            <!-- GRID VIEW -->
            <div v-else class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-3">
              <div
                v-for="item in drive.items"
                :key="item.id"
                class="group relative flex flex-col rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden hover:border-blue-400 transition-colors"
                :class="selectedIds.has(item.id) ? 'ring-2 ring-blue-500 border-blue-500' : ''"
              >
                <div class="absolute top-2 left-2 z-10">
                  <input
                    type="checkbox"
                    :checked="selectedIds.has(item.id)"
                    @change="toggleItemSelect(item.id)"
                    class="h-4 w-4 accent-blue-600 cursor-pointer rounded"
                  />
                </div>

                <button
                  type="button"
                  @click="handleItemOpen(item)"
                  class="flex h-32 w-full items-center justify-center bg-slate-50 dark:bg-slate-800/50 overflow-hidden cursor-pointer"
                >
                  <img
                    v-if="item.item_type === 'file' && isPreviewableImage(item.mime_type, item.name)"
                    :src="driveFileContentUrl(item.id, { disposition: 'inline' })"
                    :alt="item.name"
                    loading="lazy"
                    class="h-full w-full object-cover"
                  />
                  <component
                    v-else
                    :is="getFileIcon(item)"
                    class="h-11 w-11"
                    :class="getFileIconColor(item)"
                  />
                </button>

                <div class="p-2.5 space-y-1.5">
                  <div class="truncate text-xs font-medium text-slate-800 dark:text-slate-100" :title="item.name">
                    {{ item.name }}
                  </div>
                  <div class="flex items-center justify-between text-[11px] text-slate-400">
                    <span>{{ item.item_type === 'folder' ? '文件夹' : formatBytes(item.size) }}</span>
                    <div class="flex items-center gap-1">
                      <button
                        type="button"
                        @click="openShareModal(item)"
                        class="rounded p-1 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                        title="分享"
                      >
                        <Share2 class="h-3 w-3" />
                      </button>
                      <button
                        type="button"
                        @click="openDetailDrawer(item)"
                        class="rounded p-1 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                        title="详情"
                      >
                        <Info class="h-3 w-3" />
                      </button>
                      <button
                        type="button"
                        @click="handleDelete([item.id], item.name)"
                        class="rounded p-1 hover:bg-rose-50 hover:text-rose-600 cursor-pointer"
                        title="删除"
                      >
                        <Trash2 class="h-3 w-3" />
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </template>
        </div>
      </div>

      <!-- Right Detail Drawer -->
      <aside
        v-if="detailOpen"
        class="w-72 sm:w-80 shrink-0 border-l border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 flex flex-col h-full overflow-hidden"
      >
        <div class="flex items-center justify-between border-b border-slate-100 dark:border-slate-800 px-4 py-3">
          <span class="text-sm font-semibold">文件详情</span>
          <button
            type="button"
            @click="detailOpen = false"
            class="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <div v-if="detailLoading" class="p-8 text-center text-xs text-slate-400">加载中...</div>
        <div v-else-if="detailData" class="flex-1 overflow-y-auto p-4 space-y-5 text-xs">
          <div class="space-y-1.5">
            <div class="flex items-center gap-2">
              <component
                :is="getFileIcon(detailData.item)"
                class="h-5 w-5 shrink-0"
                :class="getFileIconColor(detailData.item)"
              />
              <span class="font-semibold text-sm break-all">{{ detailData.item.name }}</span>
            </div>
            <div class="flex flex-wrap gap-2 pt-2">
              <button
                v-if="detailData.item.item_type === 'file'"
                type="button"
                @click="openPreview(detailData.item)"
                class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-2.5 py-1.5 text-white hover:bg-blue-700 cursor-pointer"
              >
                <Eye class="h-3.5 w-3.5" />
                预览
              </button>
              <a
                v-if="detailData.item.item_type === 'file'"
                :href="driveFileContentUrl(detailData.item.id, { disposition: 'attachment' })"
                :download="detailData.item.name"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800"
              >
                <Download class="h-3.5 w-3.5" />
                下载
              </a>
              <button
                type="button"
                @click="openShareModal(detailData.item)"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
              >
                <Share2 class="h-3.5 w-3.5" />
                分享
              </button>
            </div>
          </div>

          <dl class="space-y-2 border-t border-slate-100 dark:border-slate-800 pt-3 text-slate-600 dark:text-slate-300">
            <div class="flex justify-between gap-2">
              <dt class="text-slate-400 shrink-0">位置</dt>
              <dd class="text-right truncate">
                /{{ detailData.breadcrumbs.map((b) => b.name).join('/') }}
              </dd>
            </div>
            <div class="flex justify-between gap-2">
              <dt class="text-slate-400 shrink-0">类型</dt>
              <dd class="text-right truncate">
                {{ detailData.item.item_type === 'folder' ? '文件夹' : detailData.item.mime_type || '文件' }}
              </dd>
            </div>
            <div v-if="detailData.item.item_type === 'file'" class="flex justify-between gap-2">
              <dt class="text-slate-400 shrink-0">大小</dt>
              <dd>{{ formatBytes(detailData.item.size) }}</dd>
            </div>
            <div class="flex justify-between gap-2">
              <dt class="text-slate-400 shrink-0">更新时间</dt>
              <dd>{{ new Date(detailData.item.updated_at).toLocaleString('zh-CN') }}</dd>
            </div>
            <div v-if="detailData.item.sha256" class="space-y-1">
              <dt class="text-slate-400">SHA-256</dt>
              <dd class="font-mono text-[10px] break-all bg-slate-50 dark:bg-slate-800 rounded p-1.5 text-slate-500">
                {{ detailData.item.sha256 }}
              </dd>
            </div>
          </dl>

          <!-- Linked Notes -->
          <div class="border-t border-slate-100 dark:border-slate-800 pt-3 space-y-2">
            <div class="font-medium text-slate-500">引用此文件的笔记（{{ detailData.linked_notes.length }}）</div>
            <p v-if="detailData.linked_notes.length === 0" class="text-slate-400">暂无笔记引用</p>
            <button
              v-for="n in detailData.linked_notes"
              :key="n.id"
              type="button"
              @click="router.push({ path: '/notes', query: { note_id: n.id } })"
              class="flex w-full items-center gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/70 px-2.5 py-2 text-left hover:bg-blue-50 dark:hover:bg-blue-950/40 cursor-pointer"
            >
              <FileText class="h-3.5 w-3.5 text-blue-600 shrink-0" />
              <span class="truncate">{{ n.title }}</span>
            </button>
          </div>

          <!-- Linked Todos -->
          <div class="border-t border-slate-100 dark:border-slate-800 pt-3 space-y-2">
            <div class="font-medium text-slate-500">关联此文件的待办（{{ detailData.linked_todos.length }}）</div>
            <p v-if="detailData.linked_todos.length === 0" class="text-slate-400">暂无待办关联</p>
            <button
              v-for="t in detailData.linked_todos"
              :key="t.id"
              type="button"
              @click="router.push({ path: '/todos', query: { todo_id: t.id } })"
              class="flex w-full items-center gap-2 rounded-lg bg-slate-50 dark:bg-slate-800/70 px-2.5 py-2 text-left hover:bg-emerald-50 dark:hover:bg-emerald-950/40 cursor-pointer"
            >
              <CheckSquare class="h-3.5 w-3.5 text-emerald-600 shrink-0" />
              <span class="truncate">{{ t.title }}</span>
            </button>
          </div>
        </div>
      </aside>

      <!-- Floating Upload Queue -->
      <div
        v-if="drive.uploadTasks.length > 0"
        class="fixed bottom-16 md:bottom-4 right-4 z-30 w-80 max-w-[calc(100vw-2rem)] rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl overflow-hidden"
      >
        <div class="flex items-center justify-between border-b border-slate-100 dark:border-slate-800 px-3.5 py-2 text-xs font-medium">
          <span>上传队列（{{ drive.uploadTasks.length }}）</span>
          <button
            type="button"
            @click="drive.clearFinishedTasks()"
            class="text-slate-400 hover:text-slate-600 cursor-pointer"
          >
            清空已完成
          </button>
        </div>
        <div class="max-h-56 overflow-y-auto divide-y divide-slate-100 dark:divide-slate-800">
          <div v-for="task in drive.uploadTasks" :key="task.id" class="px-3.5 py-2.5 text-xs space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <span class="truncate font-medium">{{ task.filename }}</span>
              <button
                v-if="task.status === 'uploading'"
                type="button"
                @click="drive.cancelUploadTask(task.id)"
                class="text-rose-500 hover:underline shrink-0 cursor-pointer"
              >
                取消
              </button>
              <span v-else-if="task.status === 'done'" class="text-emerald-600 shrink-0">完成</span>
              <span v-else class="text-rose-500 shrink-0">{{ task.status === 'aborted' ? '已取消' : '失败' }}</span>
            </div>
            <div class="h-1.5 w-full rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden">
              <div
                class="h-full rounded-full transition-all"
                :class="task.status === 'error' ? 'bg-rose-500' : task.status === 'done' ? 'bg-emerald-500' : 'bg-blue-600'"
                :style="{ width: `${task.percent}%` }"
              />
            </div>
            <div v-if="task.error" class="text-[11px] text-rose-500">{{ task.error }}</div>
            <div v-else class="text-[11px] text-slate-400">
              {{ formatBytes(task.loaded) }} / {{ formatBytes(task.size) }} ({{ task.percent }}%)
            </div>
          </div>
        </div>
      </div>

      <!-- Toast -->
      <div
        v-if="toastMsg"
        class="fixed bottom-16 md:bottom-5 left-1/2 -translate-x-1/2 z-50 rounded-full bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900 px-4 py-2 text-xs font-medium shadow-lg"
      >
        {{ toastMsg }}
      </div>

      <!-- Move Modal -->
      <div
        v-if="moveModalOpen"
        class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4"
        @click.self="moveModalOpen = false"
      >
        <div
          class="w-full max-w-md rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 p-5 shadow-2xl space-y-4"
        >
          <div class="flex items-center justify-between">
            <h3 class="text-sm font-semibold">移动 {{ moveTargetIds.length }} 项到目标文件夹</h3>
            <button type="button" @click="moveModalOpen = false" class="p-1 text-slate-400 cursor-pointer">
              <X class="h-4 w-4" />
            </button>
          </div>
          <div class="max-h-64 overflow-y-auto rounded-xl border border-slate-200 dark:border-slate-700 p-1.5 space-y-0.5 text-xs">
            <button
              type="button"
              @click="moveDestinationId = null"
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 cursor-pointer"
              :class="moveDestinationId === null ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 font-medium' : 'hover:bg-slate-50 dark:hover:bg-slate-800'"
            >
              <Home class="h-3.5 w-3.5" />
              <span>云盘根目录</span>
            </button>
            <button
              v-for="node in flattenedFolderTree"
              :key="node.id"
              type="button"
              :disabled="moveTargetIds.includes(node.id)"
              @click="moveDestinationId = node.id"
              class="flex w-full items-center gap-2 rounded-lg py-2 pr-2 disabled:opacity-40 cursor-pointer"
              :style="{ paddingLeft: `${12 + node.depth * 14}px` }"
              :class="moveDestinationId === node.id ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 font-medium' : 'hover:bg-slate-50 dark:hover:bg-slate-800'"
            >
              <Folder class="h-3.5 w-3.5 text-amber-500 shrink-0" />
              <span class="truncate">{{ node.name }}</span>
            </button>
          </div>
          <div class="flex justify-end gap-2 text-xs">
            <button
              type="button"
              @click="moveModalOpen = false"
              class="rounded-lg border border-slate-200 dark:border-slate-700 px-3 py-1.5 cursor-pointer"
            >
              取消
            </button>
            <button
              type="button"
              @click="confirmMove"
              class="rounded-lg bg-blue-600 px-4 py-1.5 font-medium text-white hover:bg-blue-700 cursor-pointer"
            >
              确认移动
            </button>
          </div>
        </div>
      </div>

      <!-- Preview Modal -->
      <DrivePreviewModal
        :open="previewOpen"
        :file="previewFile"
        :siblings="previewableSiblings"
        :allow-share="true"
        @close="previewOpen = false"
        @select="(f) => (previewFile = f)"
        @share="(f) => openShareModal({ id: f.id, name: f.name, item_type: 'file' })"
      />

      <!-- Share Modal -->
      <DriveShareModal
        :open="shareModalOpen"
        :item="shareTarget"
        @close="shareModalOpen = false"
        @changed="refreshCurrentView()"
      />
    </div>
  </AppShell>
</template>
