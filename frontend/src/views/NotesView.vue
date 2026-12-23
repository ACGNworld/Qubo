<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import {
  Folder as FolderIcon,
  FolderPlus,
  Pin,
  Plus,
  Search,
  Trash2,
  Paperclip,
  ArrowLeft,
  Columns2,
  Eye,
  Edit3,
  Tag as TagIcon,
  Menu,
  X,
  Archive,
  Share2,
  Link2,
  HardDrive,
} from 'lucide-vue-next';
import AppShell from '@/components/AppShell.vue';
import MarkdownEditor, { type WikiCandidate } from '@/components/MarkdownEditor.vue';
import MarkdownPreview from '@/components/MarkdownPreview.vue';
import ShareModal from '@/components/ShareModal.vue';
import DrivePickerModal from '@/components/DrivePickerModal.vue';
import DrivePreviewModal, { type PreviewableFile } from '@/components/DrivePreviewModal.vue';
import { api } from '@/api/client';
import { useMetaStore } from '@/stores/meta';
import { useNotesStore } from '@/stores/notes';
import type { DriveItem, Note, NoteLinksResponse, Todo } from '@/types/api';
import { isPreviewableImage } from '@/utils/drive';

const route = useRoute();
const router = useRouter();
const meta = useMetaStore();
const notesStore = useNotesStore();

const selectedFolderId = ref<string | null>(null);
const selectedTagId = ref<string | null>(null);
const showArchived = ref(false);
const searchQuery = ref('');
const sortBy = ref<'updated' | 'created'>('updated');
const showMobileSidebar = ref(false);
const mobileInEditor = ref(false);
const shareModalOpen = ref(false);
const drivePickerOpen = ref(false);
const drivePreviewOpen = ref(false);
const drivePreviewFile = ref<PreviewableFile | null>(null);

const viewMode = ref<'edit' | 'split' | 'preview'>(
  typeof window !== 'undefined' && window.innerWidth >= 1024 ? 'split' : 'edit',
);

const newFolderName = ref('');
const showNewFolder = ref(false);
const newTagName = ref('');
const showNewTag = ref(false);
const showTagPicker = ref(false);

const editorRef = ref<InstanceType<typeof MarkdownEditor> | null>(null);
const fileInputRef = ref<HTMLInputElement | null>(null);

const draftTitle = ref('');
const draftContent = ref('');
const draftFolderId = ref<string | null>(null);
const draftTagIds = ref<string[]>([]);
const saveStatus = ref<'idle' | 'saving' | 'saved' | 'error'>('idle');
const saveErrorMsg = ref('');
const pendingLocalDraft = ref<{ title: string; content_md: string } | null>(null);

const noteLinks = ref<NoteLinksResponse>({
  outgoing_notes: [],
  incoming_notes: [],
  linked_todos: [],
  linked_drive_items: [],
});
const todoCandidates = ref<WikiCandidate[]>([]);

let saveTimer: ReturnType<typeof setTimeout> | null = null;
let searchTimer: ReturnType<typeof setTimeout> | null = null;

const activeNote = computed<Note | null>(
  () => notesStore.notes.find((n) => n.id === notesStore.activeNoteId) ?? null,
);

const wikiCandidates = computed<WikiCandidate[]>(() => {
  const noteOpts: WikiCandidate[] = notesStore.notes
    .filter((n) => n.title.trim().length > 0)
    .map((n) => ({ type: 'note', title: n.title.trim() }));
  return [...noteOpts, ...todoCandidates.value];
});

const hasAnyLinks = computed(
  () =>
    noteLinks.value.outgoing_notes.length > 0 ||
    noteLinks.value.incoming_notes.length > 0 ||
    noteLinks.value.linked_todos.length > 0 ||
    (noteLinks.value.linked_drive_items?.length ?? 0) > 0,
);

function draftStorageKey(noteId: string) {
  return `mytodo_note_draft_${noteId}`;
}

async function loadNoteLinks(noteId: string) {
  try {
    noteLinks.value = await api.get<NoteLinksResponse>(`/notes/${noteId}/links`);
  } catch {
    noteLinks.value = { outgoing_notes: [], incoming_notes: [], linked_todos: [], linked_drive_items: [] };
  }
}

function handleInsertDriveFiles(files: DriveItem[]) {
  if (!files.length) return;
  const snippets = files.map((f) => {
    const isImg = isPreviewableImage(f.mime_type, f.name);
    return isImg
      ? `![${f.name}](/api/v1/drive/files/${f.id}/content?disposition=inline)\n`
      : `[${f.name}](/api/v1/drive/files/${f.id}/content)\n`;
  });
  const text = snippets.join('');
  if (editorRef.value) {
    editorRef.value.insertSnippet(text);
  } else {
    draftContent.value += `\n${text}`;
  }
  scheduleSave();
}

function loadNoteIntoEditor(note: Note | null) {
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  pendingLocalDraft.value = null;
  saveStatus.value = 'idle';
  saveErrorMsg.value = '';
  showTagPicker.value = false;

  if (!note) {
    draftTitle.value = '';
    draftContent.value = '';
    draftFolderId.value = null;
    draftTagIds.value = [];
    noteLinks.value = { outgoing_notes: [], incoming_notes: [], linked_todos: [], linked_drive_items: [] };
    return;
  }

  draftTitle.value = note.title;
  draftContent.value = note.content_md;
  draftFolderId.value = note.folder_id;
  draftTagIds.value = note.tags.map((t) => t.id);
  void loadNoteLinks(note.id);

  try {
    const raw = localStorage.getItem(draftStorageKey(note.id));
    if (raw) {
      const parsed = JSON.parse(raw) as {
        title: string;
        content_md: string;
        saved_at: number;
      };
      if (
        (parsed.title !== note.title || parsed.content_md !== note.content_md) &&
        parsed.saved_at > note.updated_at
      ) {
        pendingLocalDraft.value = { title: parsed.title, content_md: parsed.content_md };
      } else {
        localStorage.removeItem(draftStorageKey(note.id));
      }
    }
  } catch {
    // ignore
  }
}

watch(
  () => notesStore.activeNoteId,
  () => {
    loadNoteIntoEditor(activeNote.value);
  },
);

async function reloadNotes() {
  await notesStore.fetchNotes({
    folder_id: showArchived.value ? null : selectedFolderId.value,
    tag_id: showArchived.value ? null : selectedTagId.value,
    archived: showArchived.value,
    q: searchQuery.value,
    sort: sortBy.value,
  });

  const qNoteId = typeof route.query.note_id === 'string' ? route.query.note_id : null;
  if (qNoteId && notesStore.notes.some((n) => n.id === qNoteId)) {
    notesStore.activeNoteId = qNoteId;
    mobileInEditor.value = true;
    loadNoteIntoEditor(activeNote.value);
  } else if (!notesStore.activeNoteId && notesStore.notes.length > 0 && window.innerWidth >= 768) {
    notesStore.activeNoteId = notesStore.notes[0].id;
    loadNoteIntoEditor(activeNote.value);
  }
}

onMounted(async () => {
  if (route.query.archived === '1') {
    showArchived.value = true;
  }
  await meta.fetchAll();
  await reloadNotes();
  try {
    const todos = await api.get<Todo[]>('/todos?view=all');
    todoCandidates.value = todos.map((t) => ({ type: 'todo', title: t.title }));
  } catch {
    // ignore
  }
});

onBeforeUnmount(() => {
  if (saveTimer) clearTimeout(saveTimer);
  if (searchTimer) clearTimeout(searchTimer);
});

watch(
  () => route.query.note_id,
  (nid) => {
    if (typeof nid === 'string' && nid) {
      if (route.query.archived === '1') showArchived.value = true;
      if (notesStore.notes.some((n) => n.id === nid)) {
        notesStore.activeNoteId = nid;
        mobileInEditor.value = true;
      } else {
        void reloadNotes();
      }
    }
  },
);

watch([selectedFolderId, selectedTagId, showArchived, sortBy], () => {
  void reloadNotes();
});

watch(searchQuery, () => {
  if (searchTimer) clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    void reloadNotes();
  }, 250);
});

function persistLocalDraft(noteId: string) {
  try {
    localStorage.setItem(
      draftStorageKey(noteId),
      JSON.stringify({
        title: draftTitle.value,
        content_md: draftContent.value,
        saved_at: Date.now(),
      }),
    );
  } catch {
    // ignore
  }
}

async function flushSave() {
  const note = activeNote.value;
  if (!note) return;

  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }

  saveStatus.value = 'saving';
  saveErrorMsg.value = '';
  try {
    await notesStore.updateNote(note.id, {
      title: draftTitle.value,
      content_md: draftContent.value,
      folder_id: draftFolderId.value,
      tag_ids: draftTagIds.value,
      expected_version: note.version,
    });
    localStorage.removeItem(draftStorageKey(note.id));
    saveStatus.value = 'saved';
    void loadNoteLinks(note.id);
  } catch (err) {
    saveStatus.value = 'error';
    saveErrorMsg.value = err instanceof Error ? err.message : '保存失败';
    persistLocalDraft(note.id);
  }
}

function scheduleSave() {
  const note = activeNote.value;
  if (!note) return;
  persistLocalDraft(note.id);
  saveStatus.value = 'saving';
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    void flushSave();
  }, 1200);
}

function handleTitleInput() {
  scheduleSave();
}

function handleContentChange(val: string) {
  draftContent.value = val;
  scheduleSave();
}

function applyLocalDraft() {
  if (!pendingLocalDraft.value) return;
  draftTitle.value = pendingLocalDraft.value.title;
  draftContent.value = pendingLocalDraft.value.content_md;
  pendingLocalDraft.value = null;
  void flushSave();
}

function discardLocalDraft() {
  if (activeNote.value) {
    localStorage.removeItem(draftStorageKey(activeNote.value.id));
  }
  pendingLocalDraft.value = null;
}

async function handleCreateNote() {
  if (saveTimer) await flushSave();
  showArchived.value = false;
  const folderId =
    selectedFolderId.value && selectedFolderId.value !== '__none__' ? selectedFolderId.value : null;
  const created = await notesStore.createNote({
    title: '',
    content_md: '',
    folder_id: folderId,
    tag_ids: selectedTagId.value ? [selectedTagId.value] : [],
  });
  notesStore.activeNoteId = created.id;
  loadNoteIntoEditor(created);
  mobileInEditor.value = true;
}

function selectNote(note: Note) {
  if (notesStore.activeNoteId !== note.id && saveTimer) {
    void flushSave();
  }
  notesStore.activeNoteId = note.id;
  mobileInEditor.value = true;
}

async function jumpToNote(noteId: string) {
  showArchived.value = false;
  selectedFolderId.value = null;
  selectedTagId.value = null;
  await reloadNotes();
  notesStore.activeNoteId = noteId;
  mobileInEditor.value = true;
}

async function togglePin() {
  const note = activeNote.value;
  if (!note) return;
  await notesStore.updateNote(note.id, { is_pinned: !note.is_pinned });
}

async function toggleArchive() {
  const note = activeNote.value;
  if (!note) return;
  await notesStore.updateNote(note.id, { is_archived: !note.is_archived });
  await reloadNotes();
}

async function handleDeleteNote() {
  const note = activeNote.value;
  if (!note) return;
  if (!window.confirm(`确定将笔记「${note.title || '无标题笔记'}」移入回收站吗？`)) return;
  localStorage.removeItem(draftStorageKey(note.id));
  await notesStore.deleteNote(note.id);
  mobileInEditor.value = false;
}

function toggleNoteTag(tagId: string) {
  const idx = draftTagIds.value.indexOf(tagId);
  if (idx === -1) draftTagIds.value.push(tagId);
  else draftTagIds.value.splice(idx, 1);
  void flushSave();
}

function handleFolderSelectChange() {
  void flushSave();
}

async function handleCreateFolder() {
  const name = newFolderName.value.trim();
  if (!name) return;
  await meta.createFolder(name);
  newFolderName.value = '';
  showNewFolder.value = false;
}

async function handleDeleteFolder(id: string) {
  if (!window.confirm('删除文件夹后，其中的笔记会移至未分类，确定删除吗？')) return;
  await meta.deleteFolder(id);
  if (selectedFolderId.value === id) selectedFolderId.value = null;
}

async function handleCreateTag() {
  const name = newTagName.value.trim();
  if (!name) return;
  await meta.createTag(name);
  newTagName.value = '';
  showNewTag.value = false;
}

async function handleDeleteTag(id: string) {
  if (!window.confirm('确定删除该标签吗？')) return;
  await meta.deleteTag(id);
  if (selectedTagId.value === id) selectedTagId.value = null;
  draftTagIds.value = draftTagIds.value.filter((tid) => tid !== id);
}

function triggerFileUpload() {
  fileInputRef.value?.click();
}

function handleFileInputChange(event: Event) {
  const input = event.target as HTMLInputElement;
  if (input.files && input.files.length > 0) {
    void editorRef.value?.uploadFiles(input.files);
    input.value = '';
  }
}

function formatTime(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  if (d.toDateString() === now.toDateString()) {
    return d.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' });
  }
  return d.toLocaleDateString('zh-CN', { month: '2-digit', day: '2-digit' });
}

function excerpt(md: string): string {
  return md.replace(/[#>*`!\[\]()\-_]/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 70) || '空白笔记';
}
</script>

<template>
  <AppShell>
    <div class="flex h-full w-full overflow-hidden">
      <!-- Folder & Tag Sidebar -->
      <div
        v-if="showMobileSidebar"
        class="fixed inset-0 z-40 bg-slate-900/35 lg:hidden"
        @click="showMobileSidebar = false"
      />
      <aside
        class="fixed inset-y-0 left-0 z-50 w-60 bg-white dark:bg-slate-900 border-r border-slate-200 dark:border-slate-800 flex flex-col justify-between p-3 transition-transform lg:static lg:translate-x-0 lg:w-52 shrink-0"
        :class="showMobileSidebar ? 'translate-x-0' : '-translate-x-full'"
      >
        <div class="space-y-5 overflow-y-auto pr-0.5">
          <div class="flex items-center justify-between lg:hidden pb-2 border-b border-slate-100 dark:border-slate-800">
            <span class="text-sm font-semibold">笔记目录</span>
            <button type="button" @click="showMobileSidebar = false" class="p-1 text-slate-400">
              <X class="h-4 w-4" />
            </button>
          </div>

          <!-- Folders -->
          <div class="space-y-1">
            <div class="flex items-center justify-between px-2 text-xs font-semibold text-slate-400">
              <span>文件夹</span>
              <button
                type="button"
                @click="showNewFolder = !showNewFolder"
                class="p-0.5 hover:text-blue-600 cursor-pointer"
                title="新建文件夹"
              >
                <FolderPlus class="h-3.5 w-3.5" />
              </button>
            </div>

            <form v-if="showNewFolder" @submit.prevent="handleCreateFolder" class="px-1 py-1 flex gap-1">
              <input
                v-model="newFolderName"
                type="text"
                placeholder="文件夹名称"
                class="w-full rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs focus:outline-none"
              />
              <button
                type="submit"
                class="rounded bg-blue-600 px-2 py-1 text-xs text-white shrink-0 cursor-pointer"
              >
                添加
              </button>
            </form>

            <button
              type="button"
              @click="
                showArchived = false;
                selectedFolderId = null;
                selectedTagId = null;
                showMobileSidebar = false;
              "
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-sm cursor-pointer"
              :class="
                !showArchived && selectedFolderId === null && selectedTagId === null
                  ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400 font-medium'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
            >
              <FolderIcon class="h-4 w-4 shrink-0" />
              <span class="truncate">全部笔记</span>
            </button>

            <button
              type="button"
              @click="
                showArchived = false;
                selectedFolderId = '__none__';
                showMobileSidebar = false;
              "
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-sm cursor-pointer"
              :class="
                !showArchived && selectedFolderId === '__none__'
                  ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400 font-medium'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
            >
              <FolderIcon class="h-4 w-4 shrink-0 text-slate-400" />
              <span class="truncate">未分类</span>
            </button>

            <div
              v-for="folder in meta.folders"
              :key="folder.id"
              class="group flex items-center justify-between rounded-lg px-2.5 py-1.5 text-sm cursor-pointer"
              :class="
                !showArchived && selectedFolderId === folder.id
                  ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400 font-medium'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
              @click="
                showArchived = false;
                selectedFolderId = folder.id;
                showMobileSidebar = false;
              "
            >
              <div class="flex items-center gap-2 min-w-0">
                <FolderIcon class="h-4 w-4 shrink-0" />
                <span class="truncate">{{ folder.name }}</span>
              </div>
              <button
                type="button"
                @click.stop="handleDeleteFolder(folder.id)"
                class="opacity-0 group-hover:opacity-100 p-0.5 text-slate-400 hover:text-rose-600 cursor-pointer"
              >
                <Trash2 class="h-3 w-3" />
              </button>
            </div>

            <button
              type="button"
              @click="
                showArchived = true;
                selectedFolderId = null;
                selectedTagId = null;
                showMobileSidebar = false;
              "
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-sm cursor-pointer"
              :class="
                showArchived
                  ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400 font-medium'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
            >
              <Archive class="h-4 w-4 shrink-0 text-slate-400" />
              <span class="truncate">已归档笔记</span>
            </button>
          </div>

          <!-- Tags -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between px-2 text-xs font-semibold text-slate-400">
              <span>标签</span>
              <button
                type="button"
                @click="showNewTag = !showNewTag"
                class="p-0.5 hover:text-blue-600 cursor-pointer"
                title="新建标签"
              >
                <Plus class="h-3.5 w-3.5" />
              </button>
            </div>

            <form v-if="showNewTag" @submit.prevent="handleCreateTag" class="px-1 py-1 flex gap-1">
              <input
                v-model="newTagName"
                type="text"
                placeholder="标签名称"
                class="w-full rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs focus:outline-none"
              />
              <button
                type="submit"
                class="rounded bg-blue-600 px-2 py-1 text-xs text-white shrink-0 cursor-pointer"
              >
                添加
              </button>
            </form>

            <div class="space-y-0.5">
              <div
                v-for="tag in meta.tags"
                :key="tag.id"
                class="group flex items-center justify-between rounded-lg px-2.5 py-1.5 text-sm cursor-pointer"
                :class="
                  !showArchived && selectedTagId === tag.id
                    ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400 font-medium'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
                "
                @click="
                  showArchived = false;
                  selectedTagId = selectedTagId === tag.id ? null : tag.id;
                  showMobileSidebar = false;
                "
              >
                <div class="flex items-center gap-2 min-w-0">
                  <TagIcon class="h-3.5 w-3.5 shrink-0" />
                  <span class="truncate">{{ tag.name }}</span>
                </div>
                <button
                  type="button"
                  @click.stop="handleDeleteTag(tag.id)"
                  class="opacity-0 group-hover:opacity-100 p-0.5 text-slate-400 hover:text-rose-600 cursor-pointer"
                >
                  <Trash2 class="h-3 w-3" />
                </button>
              </div>
              <p v-if="meta.tags.length === 0" class="px-2.5 text-xs text-slate-400">暂无标签</p>
            </div>
          </div>
        </div>
      </aside>

      <!-- Notes List Column -->
      <section
        class="w-full md:w-72 lg:w-76 shrink-0 border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 flex flex-col h-full"
        :class="mobileInEditor ? 'hidden md:flex' : 'flex'"
      >
        <div class="p-3 border-b border-slate-100 dark:border-slate-800 space-y-2.5">
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                @click="showMobileSidebar = true"
                class="lg:hidden rounded-lg p-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
              >
                <Menu class="h-4.5 w-4.5" />
              </button>
              <h2 class="text-sm font-semibold">{{ showArchived ? '已归档' : '笔记' }}</h2>
              <span class="text-xs text-slate-400">({{ notesStore.notes.length }})</span>
            </div>

            <div class="flex items-center gap-1.5">
              <select
                v-model="sortBy"
                class="rounded-md border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs text-slate-600 dark:text-slate-300 focus:outline-none"
              >
                <option value="updated">按更新</option>
                <option value="created">按创建</option>
              </select>
              <button
                type="button"
                @click="handleCreateNote"
                class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-2.5 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer"
              >
                <Plus class="h-3.5 w-3.5" />
                新建
              </button>
            </div>
          </div>

          <div class="relative">
            <Search class="absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
            <input
              v-model="searchQuery"
              type="search"
              placeholder="筛选笔记..."
              class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 pl-8 pr-3 py-1.5 text-xs focus:bg-white dark:focus:bg-slate-900 focus:border-blue-500 focus:outline-none"
            />
          </div>
        </div>

        <div class="flex-1 overflow-y-auto divide-y divide-slate-100 dark:divide-slate-800">
          <div
            v-if="notesStore.loading && notesStore.notes.length === 0"
            class="p-6 text-center text-xs text-slate-400"
          >
            加载中...
          </div>
          <div
            v-else-if="notesStore.notes.length === 0"
            class="p-8 text-center text-xs text-slate-400 space-y-2"
          >
            <p>暂无符合条件的笔记</p>
            <button
              v-if="!showArchived"
              type="button"
              @click="handleCreateNote"
              class="text-blue-600 hover:underline cursor-pointer"
            >
              点击新建第一篇笔记
            </button>
          </div>

          <button
            v-for="note in notesStore.notes"
            :key="note.id"
            type="button"
            @click="selectNote(note)"
            class="w-full text-left px-3.5 py-3 transition-colors cursor-pointer space-y-1"
            :class="
              notesStore.activeNoteId === note.id
                ? 'bg-blue-50/70 dark:bg-blue-950/40'
                : 'hover:bg-slate-50 dark:hover:bg-slate-800/50'
            "
          >
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 min-w-0">
                <Pin v-if="note.is_pinned" class="h-3 w-3 text-amber-500 shrink-0" />
                <span class="truncate text-sm font-medium text-slate-900 dark:text-slate-100">
                  {{ note.title || '无标题笔记' }}
                </span>
              </div>
              <span class="text-[11px] text-slate-400 shrink-0">
                {{ formatTime(note.updated_at) }}
              </span>
            </div>
            <p class="text-xs text-slate-500 dark:text-slate-400 line-clamp-2">
              {{ excerpt(note.content_md) }}
            </p>
            <div v-if="note.tags.length > 0" class="flex flex-wrap gap-1 pt-0.5">
              <span
                v-for="tag in note.tags"
                :key="tag.id"
                class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-300"
              >
                #{{ tag.name }}
              </span>
            </div>
          </button>
        </div>

        <button
          type="button"
          @click="handleCreateNote"
          class="md:hidden fixed right-4 bottom-18 z-20 flex h-12 w-12 items-center justify-center rounded-full bg-blue-600 text-white shadow-lg hover:bg-blue-700"
          aria-label="新建笔记"
        >
          <Plus class="h-5 w-5" />
        </button>
      </section>

      <!-- Editor & Preview Workspace -->
      <section
        class="flex-1 min-w-0 flex flex-col bg-white dark:bg-slate-900 h-full"
        :class="mobileInEditor ? 'flex' : 'hidden md:flex'"
      >
        <template v-if="activeNote">
          <!-- Top Toolbar -->
          <div class="border-b border-slate-200 dark:border-slate-800 px-3 sm:px-5 py-2.5 flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0 flex-1">
              <button
                type="button"
                @click="mobileInEditor = false"
                class="md:hidden rounded-lg p-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
              >
                <ArrowLeft class="h-4.5 w-4.5" />
              </button>
              <input
                v-model="draftTitle"
                @input="handleTitleInput"
                type="text"
                placeholder="输入笔记标题..."
                class="w-full min-w-0 bg-transparent text-base sm:text-lg font-semibold text-slate-900 dark:text-slate-100 placeholder:text-slate-300 dark:placeholder:text-slate-600 focus:outline-none"
              />
            </div>

            <div class="flex items-center gap-1 shrink-0">
              <span class="text-xs px-1.5">
                <span v-if="saveStatus === 'saving'" class="text-slate-400">保存中...</span>
                <span v-else-if="saveStatus === 'saved'" class="text-emerald-600">已保存</span>
                <button
                  v-else-if="saveStatus === 'error'"
                  type="button"
                  @click="flushSave"
                  class="text-rose-600 hover:underline cursor-pointer"
                  :title="saveErrorMsg"
                >
                  重试保存
                </button>
              </span>

              <div class="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 p-0.5 text-xs">
                <button
                  type="button"
                  @click="viewMode = 'edit'"
                  class="rounded-md px-2 py-1 flex items-center gap-1 cursor-pointer"
                  :class="
                    viewMode === 'edit'
                      ? 'bg-white dark:bg-slate-900 text-blue-600 shadow-2xs'
                      : 'text-slate-600 dark:text-slate-300'
                  "
                >
                  <Edit3 class="h-3.5 w-3.5" />
                  <span class="hidden sm:inline">编辑</span>
                </button>
                <button
                  type="button"
                  @click="viewMode = 'split'"
                  class="hidden lg:flex rounded-md px-2 py-1 items-center gap-1 cursor-pointer"
                  :class="
                    viewMode === 'split'
                      ? 'bg-white dark:bg-slate-900 text-blue-600 shadow-2xs'
                      : 'text-slate-600 dark:text-slate-300'
                  "
                >
                  <Columns2 class="h-3.5 w-3.5" />
                  <span>分栏</span>
                </button>
                <button
                  type="button"
                  @click="viewMode = 'preview'"
                  class="rounded-md px-2 py-1 flex items-center gap-1 cursor-pointer"
                  :class="
                    viewMode === 'preview'
                      ? 'bg-white dark:bg-slate-900 text-blue-600 shadow-2xs'
                      : 'text-slate-600 dark:text-slate-300'
                  "
                >
                  <Eye class="h-3.5 w-3.5" />
                  <span class="hidden sm:inline">预览</span>
                </button>
              </div>

              <button
                type="button"
                @click="triggerFileUpload"
                class="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                title="上传图片或附件"
              >
                <Paperclip class="h-4 w-4" />
              </button>
              <button
                type="button"
                @click="drivePickerOpen = true"
                class="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                title="从云盘插入文件"
              >
                <HardDrive class="h-4 w-4" />
              </button>
              <input
                ref="fileInputRef"
                type="file"
                multiple
                class="hidden"
                @change="handleFileInputChange"
              />

              <button
                type="button"
                @click="shareModalOpen = true"
                class="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                title="只读分享"
              >
                <Share2 class="h-4 w-4" />
              </button>

              <button
                type="button"
                @click="togglePin"
                class="rounded-lg p-1.5 cursor-pointer"
                :class="
                  activeNote.is_pinned
                    ? 'bg-amber-50 dark:bg-amber-950/60 text-amber-600'
                    : 'text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800'
                "
                title="置顶/取消置顶"
              >
                <Pin class="h-4 w-4" />
              </button>

              <button
                type="button"
                @click="toggleArchive"
                class="rounded-lg p-1.5 cursor-pointer"
                :class="
                  activeNote.is_archived
                    ? 'bg-blue-50 dark:bg-blue-950 text-blue-600'
                    : 'text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800'
                "
                :title="activeNote.is_archived ? '取消归档' : '归档笔记'"
              >
                <Archive class="h-4 w-4" />
              </button>

              <button
                type="button"
                @click="handleDeleteNote"
                class="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-rose-50 dark:hover:bg-rose-950/60 hover:text-rose-600 cursor-pointer"
                title="移入回收站"
              >
                <Trash2 class="h-4 w-4" />
              </button>
            </div>
          </div>

          <!-- Metadata Bar -->
          <div class="border-b border-slate-100 dark:border-slate-800 px-3 sm:px-5 py-1.5 flex flex-wrap items-center gap-2 text-xs bg-slate-50/50 dark:bg-slate-950/40">
            <select
              v-model="draftFolderId"
              @change="handleFolderSelectChange"
              class="rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs text-slate-600 dark:text-slate-300 focus:outline-none"
            >
              <option :value="null">未分类文件夹</option>
              <option v-for="f in meta.folders" :key="f.id" :value="f.id">{{ f.name }}</option>
            </select>

            <div class="relative flex flex-wrap items-center gap-1.5">
              <span
                v-for="tag in meta.tags.filter((t) => draftTagIds.includes(t.id))"
                :key="tag.id"
                class="inline-flex items-center gap-1 rounded-full bg-blue-50 dark:bg-blue-950 border border-blue-200 dark:border-blue-800 px-2 py-0.5 text-[11px] text-blue-700 dark:text-blue-300"
              >
                #{{ tag.name }}
                <button type="button" @click="toggleNoteTag(tag.id)" class="hover:text-rose-600 cursor-pointer">
                  ×
                </button>
              </span>

              <button
                type="button"
                @click="showTagPicker = !showTagPicker"
                class="inline-flex items-center gap-1 rounded-full border border-dashed border-slate-300 dark:border-slate-700 px-2 py-0.5 text-[11px] text-slate-500 hover:border-blue-400 hover:text-blue-600 cursor-pointer"
              >
                + 标签
              </button>

              <div
                v-if="showTagPicker"
                class="absolute left-0 top-7 z-30 w-52 rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 p-2 shadow-lg space-y-1"
              >
                <p v-if="meta.tags.length === 0" class="text-xs text-slate-400 px-2 py-1">
                  请先在左侧创建标签
                </p>
                <button
                  v-for="tag in meta.tags"
                  :key="tag.id"
                  type="button"
                  @click="toggleNoteTag(tag.id)"
                  class="flex w-full items-center justify-between rounded-lg px-2.5 py-1 text-xs hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
                >
                  <span># {{ tag.name }}</span>
                  <span v-if="draftTagIds.includes(tag.id)" class="text-blue-600 font-semibold">✓</span>
                </button>
              </div>
            </div>
          </div>

          <!-- Draft Recovery Banner -->
          <div
            v-if="pendingLocalDraft"
            class="flex items-center justify-between gap-3 bg-amber-50 dark:bg-amber-950/60 border-b border-amber-200 dark:border-amber-900 px-4 py-2 text-xs text-amber-800 dark:text-amber-300"
          >
            <span>检测到本地有未同步到服务器的草稿内容，是否恢复？</span>
            <div class="flex items-center gap-2 shrink-0">
              <button
                type="button"
                @click="applyLocalDraft"
                class="rounded bg-amber-600 px-2.5 py-1 text-white hover:bg-amber-700 cursor-pointer"
              >
                恢复草稿
              </button>
              <button
                type="button"
                @click="discardLocalDraft"
                class="rounded border border-amber-300 dark:border-amber-700 px-2.5 py-1 cursor-pointer"
              >
                丢弃
              </button>
            </div>
          </div>

          <!-- Split / Edit / Preview Area -->
          <div class="flex-1 min-h-0 flex overflow-hidden">
            <div
              v-show="viewMode === 'edit' || viewMode === 'split'"
              class="h-full min-w-0 flex-1 overflow-hidden"
              :class="viewMode === 'split' ? 'border-r border-slate-200 dark:border-slate-800' : ''"
            >
              <MarkdownEditor
                ref="editorRef"
                :model-value="draftContent"
                :wiki-candidates="wikiCandidates"
                @update:model-value="handleContentChange"
                @save-shortcut="flushSave"
                @upload-start="saveStatus = 'saving'"
                @upload-end="
                  (err) => {
                    if (err) {
                      saveStatus = 'error';
                      saveErrorMsg = err;
                    } else {
                      scheduleSave();
                    }
                  }
                "
              />
            </div>

            <div
              v-show="viewMode === 'preview' || viewMode === 'split'"
              class="h-full min-w-0 flex-1 overflow-y-auto px-5 py-4 bg-white dark:bg-slate-900"
            >
              <MarkdownPreview :content="draftContent" />
            </div>
          </div>

          <!-- Bidirectional Links & Related Todos Footer -->
          <div
            v-if="hasAnyLinks"
            class="border-t border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/60 px-4 py-2 text-xs flex flex-wrap items-center gap-2"
          >
            <span class="inline-flex items-center gap-1 font-medium text-slate-500">
              <Link2 class="h-3.5 w-3.5" />
              关联关系：
            </span>

            <button
              v-for="n in noteLinks.outgoing_notes"
              :key="`out-${n.id}`"
              type="button"
              @click="jumpToNote(n.id)"
              class="rounded-md border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 px-2 py-0.5 text-slate-700 dark:text-slate-200 hover:border-blue-400 cursor-pointer"
            >
              → {{ n.title || '无标题笔记' }}
            </button>

            <button
              v-for="n in noteLinks.incoming_notes"
              :key="`in-${n.id}`"
              type="button"
              @click="jumpToNote(n.id)"
              class="rounded-md border border-blue-200 dark:border-blue-900 bg-blue-50/70 dark:bg-blue-950/50 px-2 py-0.5 text-blue-700 dark:text-blue-300 hover:border-blue-400 cursor-pointer"
            >
              ← {{ n.title || '无标题笔记' }}
            </button>

            <button
              v-for="t in noteLinks.linked_todos"
              :key="`todo-${t.id}`"
              type="button"
              @click="router.push({ path: '/todos', query: { todo_id: t.id } })"
              class="rounded-md border border-emerald-200 dark:border-emerald-900 bg-emerald-50/70 dark:bg-emerald-950/50 px-2 py-0.5 text-emerald-700 dark:text-emerald-300 hover:border-emerald-400 cursor-pointer"
            >
              ✓ {{ t.title }}
            </button>

            <button
              v-for="d in noteLinks.linked_drive_items ?? []"
              :key="`drive-${d.id}`"
              type="button"
              @click="
                drivePreviewFile = {
                  id: d.id,
                  name: d.name,
                  mime_type: d.mime_type,
                  size: d.size,
                  updated_at: d.updated_at,
                };
                drivePreviewOpen = true;
              "
              class="inline-flex items-center gap-1 rounded-md border border-indigo-200 dark:border-indigo-900 bg-indigo-50/70 dark:bg-indigo-950/50 px-2 py-0.5 text-indigo-700 dark:text-indigo-300 hover:border-indigo-400 cursor-pointer"
            >
              <HardDrive class="h-3 w-3 shrink-0" />
              <span>{{ d.name }}</span>
            </button>
          </div>
        </template>

        <div
          v-else
          class="flex-1 flex flex-col items-center justify-center text-slate-400 space-y-3 p-6"
        >
          <p class="text-sm">选择左侧笔记，或新建一篇 Markdown 笔记</p>
          <button
            type="button"
            @click="handleCreateNote"
            class="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 cursor-pointer"
          >
            <Plus class="h-4 w-4" />
            新建笔记
          </button>
        </div>
      </section>
    </div>

    <ShareModal
      v-if="activeNote"
      :open="shareModalOpen"
      :note-id="activeNote.id"
      :note-title="activeNote.title"
      @close="shareModalOpen = false"
    />

    <DrivePickerModal
      :open="drivePickerOpen"
      :multiple="true"
      title="从云盘插入文件到笔记"
      @close="drivePickerOpen = false"
      @confirm="handleInsertDriveFiles"
    />

    <DrivePreviewModal
      :open="drivePreviewOpen"
      :file="drivePreviewFile"
      @close="drivePreviewOpen = false"
    />
  </AppShell>
</template>
