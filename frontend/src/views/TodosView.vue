<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import {
  Inbox,
  Calendar,
  CalendarDays,
  ListTodo,
  CheckCircle2,
  FileCheck2,
  Archive,
  Plus,
  Search,
  Trash2,
  FolderPlus,
  Tag as TagIcon,
  Check,
  Menu,
  X,
  Repeat,
  FileText,
  ChevronDown,
  ChevronRight,
  ListChecks,
  Pencil,
  Layers,
} from 'lucide-vue-next';
import AppShell from '@/components/AppShell.vue';
import TodoModal from '@/components/TodoModal.vue';
import { useMetaStore } from '@/stores/meta';
import { useTodosStore, type TodoView } from '@/stores/todos';
import type { InlineStepInput, NoteTask, Todo, TodoGroup } from '@/types/api';

type GroupByMode = 'group' | 'priority' | 'due' | 'flat';

const GROUP_MODE_STORAGE_KEY = 'mytodo_todo_group_mode';

const route = useRoute();
const router = useRouter();
const meta = useMetaStore();
const todosStore = useTodosStore();

const activeView = ref<TodoView>('today');
const selectedCategoryId = ref<string | null>(null);
const selectedTagId = ref<string | null>(null);
const searchQuery = ref('');
const quickTitle = ref('');
const showMobileSidebar = ref(false);

const groupByMode = ref<GroupByMode>(
  (localStorage.getItem(GROUP_MODE_STORAGE_KEY) as GroupByMode) || 'group',
);

const newCategoryName = ref('');
const showNewCategory = ref(false);

const showNewGroup = ref(false);
const newGroupName = ref('');
const groupQuickInputs = reactive<Record<string, string>>({});
const expandedStepTodos = reactive<Record<string, boolean>>({});
const inlineStepInputs = reactive<Record<string, string>>({});
const localBucketCollapsed = reactive<Record<string, boolean>>({});

const modalOpen = ref(false);
const editingTodo = ref<Todo | null>(null);
const modalDefaultGroupId = ref<string | null>(null);

let searchTimer: ReturnType<typeof setTimeout> | null = null;

const smartViews: { id: TodoView; label: string; icon: typeof Inbox }[] = [
  { id: 'inbox', label: '收集箱', icon: Inbox },
  { id: 'today', label: '今天', icon: Calendar },
  { id: 'upcoming', label: '未来 7 天', icon: CalendarDays },
  { id: 'all', label: '全部待办', icon: ListTodo },
  { id: 'from_notes', label: '来自笔记', icon: FileCheck2 },
  { id: 'completed', label: '已完成', icon: CheckCircle2 },
  { id: 'archived', label: '已归档', icon: Archive },
];

const isNoteTasksView = computed(() => !selectedCategoryId.value && activeView.value === 'from_notes');

const viewTitle = computed(() => {
  if (selectedCategoryId.value) {
    return meta.categories.find((c) => c.id === selectedCategoryId.value)?.name ?? '清单';
  }
  return smartViews.find((v) => v.id === activeView.value)?.label ?? '待办';
});

const visibleGroups = computed<TodoGroup[]>(() => {
  if (selectedCategoryId.value) {
    return meta.todoGroups.filter(
      (g) => g.category_id === selectedCategoryId.value || g.category_id === null,
    );
  }
  return meta.todoGroups;
});

interface TodoSection {
  key: string;
  label: string;
  items: Todo[];
  customGroup?: TodoGroup;
  collapsed: boolean;
}

const groupedSections = computed<TodoSection[]>(() => {
  const list = todosStore.todos;

  if (groupByMode.value === 'flat') {
    return [{ key: 'flat', label: '', items: list, collapsed: false }];
  }

  if (groupByMode.value === 'group') {
    const sections: TodoSection[] = [];
    const customIds = new Set(visibleGroups.value.map((g) => g.id));

    for (const grp of visibleGroups.value) {
      sections.push({
        key: grp.id,
        label: grp.name,
        items: list.filter((t) => t.group_id === grp.id),
        customGroup: grp,
        collapsed: grp.is_collapsed,
      });
    }

    const ungrouped = list.filter((t) => !t.group_id || !customIds.has(t.group_id));
    if (sections.length === 0 || ungrouped.length > 0) {
      sections.push({
        key: '__ungrouped__',
        label: sections.length === 0 ? '全部事项' : '未分组',
        items: ungrouped,
        collapsed: !!localBucketCollapsed['__ungrouped__'],
      });
    }
    return sections;
  }

  if (groupByMode.value === 'priority') {
    const defs = [
      { key: 'p3', label: 'P1 · 高优先级', match: (t: Todo) => t.priority === 3 },
      { key: 'p2', label: 'P2 · 中优先级', match: (t: Todo) => t.priority === 2 },
      { key: 'p1', label: 'P3 · 低优先级', match: (t: Todo) => t.priority === 1 },
      { key: 'p0', label: '无优先级', match: (t: Todo) => t.priority === 0 },
    ];
    return defs
      .map((d) => ({
        key: d.key,
        label: d.label,
        items: list.filter(d.match),
        collapsed: !!localBucketCollapsed[d.key],
      }))
      .filter((s) => s.items.length > 0);
  }

  // groupByMode === 'due'
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const endOfToday = startOfToday + 86_400_000;
  const endOf7Days = startOfToday + 7 * 86_400_000;

  const dueDefs = [
    {
      key: 'overdue',
      label: '已逾期',
      match: (t: Todo) => t.status === 'pending' && t.due_at !== null && t.due_at < startOfToday,
    },
    {
      key: 'today',
      label: '今天',
      match: (t: Todo) => t.due_at !== null && t.due_at >= startOfToday && t.due_at < endOfToday,
    },
    {
      key: 'upcoming',
      label: '未来 7 天',
      match: (t: Todo) => t.due_at !== null && t.due_at >= endOfToday && t.due_at < endOf7Days,
    },
    {
      key: 'later',
      label: '更晚 / 无截止日期',
      match: (t: Todo) =>
        t.due_at === null ||
        t.due_at >= endOf7Days ||
        (t.status === 'done' && t.due_at < startOfToday),
    },
  ];
  return dueDefs
    .map((d) => ({
      key: d.key,
      label: d.label,
      items: list.filter(d.match),
      collapsed: !!localBucketCollapsed[d.key],
    }))
    .filter((s) => s.items.length > 0);
});

watch(groupByMode, (mode) => {
  localStorage.setItem(GROUP_MODE_STORAGE_KEY, mode);
});

async function reloadList() {
  if (isNoteTasksView.value) {
    await todosStore.fetchNoteTasks();
    return;
  }
  await todosStore.fetchTodos({
    view: selectedCategoryId.value ? 'all' : activeView.value,
    category_id: selectedCategoryId.value,
    tag_id: selectedTagId.value,
    archived: !selectedCategoryId.value && activeView.value === 'archived',
    q: searchQuery.value,
  });

  const qTodoId = typeof route.query.todo_id === 'string' ? route.query.todo_id : null;
  if (qTodoId) {
    const found = todosStore.todos.find((t) => t.id === qTodoId);
    if (found) {
      editingTodo.value = found;
      modalOpen.value = true;
    }
  }
}

function handleViewKeydown(e: KeyboardEvent) {
  if (e.altKey && e.key.toLowerCase() === 'n') {
    e.preventDefault();
    openCreateModal(null);
  }
}

onMounted(async () => {
  window.addEventListener('keydown', handleViewKeydown);
  if (route.query.archived === '1') {
    activeView.value = 'archived';
  } else if (route.query.todo_id) {
    activeView.value = 'all';
  }
  await meta.fetchAll();
  await reloadList();
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleViewKeydown);
  if (searchTimer) clearTimeout(searchTimer);
});

watch([activeView, selectedCategoryId, selectedTagId], () => {
  void reloadList();
});

watch(searchQuery, () => {
  if (isNoteTasksView.value) return;
  if (searchTimer) clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    void reloadList();
  }, 250);
});

function selectSmartView(view: TodoView) {
  selectedCategoryId.value = null;
  activeView.value = view;
  showMobileSidebar.value = false;
}

function selectCategory(id: string) {
  selectedCategoryId.value = id;
  showMobileSidebar.value = false;
}

async function handleQuickAdd(groupId: string | null = null) {
  const title = groupId ? (groupQuickInputs[groupId] ?? '').trim() : quickTitle.value.trim();
  if (!title) return;

  let due_at: number | null = null;
  if (!selectedCategoryId.value && activeView.value === 'today') {
    const endOfToday = new Date();
    endOfToday.setHours(23, 59, 0, 0);
    due_at = endOfToday.getTime();
  }

  await todosStore.createTodo({
    title,
    due_at,
    category_id: selectedCategoryId.value,
    group_id: groupId,
    tag_ids: selectedTagId.value ? [selectedTagId.value] : [],
  });

  if (groupId) {
    groupQuickInputs[groupId] = '';
  } else {
    quickTitle.value = '';
  }
  if (activeView.value === 'completed' || activeView.value === 'archived') {
    activeView.value = 'all';
  }
}

async function toggleStatus(todo: Todo) {
  const nextStatus = todo.status === 'done' ? 'pending' : 'done';
  await todosStore.updateTodo(todo.id, { status: nextStatus });
  await reloadList();
}

async function handleToggleNoteTask(task: NoteTask) {
  await todosStore.toggleNoteTask(task.id, !task.is_done);
}

async function jumpToNote(noteId: string) {
  await router.push({ path: '/notes', query: { note_id: noteId } });
}

function openCreateModal(groupId: string | null = null) {
  editingTodo.value = null;
  modalDefaultGroupId.value = groupId;
  modalOpen.value = true;
}

function openEditModal(todo: Todo) {
  editingTodo.value = todo;
  modalDefaultGroupId.value = null;
  modalOpen.value = true;
}

async function handleSaveModal(payload: {
  id?: string;
  title: string;
  description: string;
  priority: number;
  due_at: number | null;
  remind_at: number | null;
  repeat_rule: string | null;
  category_id: string | null;
  group_id: string | null;
  tag_ids: string[];
  linked_note_ids: string[];
  linked_drive_item_ids: string[];
  steps?: InlineStepInput[];
}) {
  if (payload.id) {
    await todosStore.updateTodo(payload.id, {
      title: payload.title,
      description: payload.description,
      priority: payload.priority,
      due_at: payload.due_at,
      remind_at: payload.remind_at,
      repeat_rule: payload.repeat_rule,
      category_id: payload.category_id,
      group_id: payload.group_id,
      tag_ids: payload.tag_ids,
      linked_note_ids: payload.linked_note_ids,
      linked_drive_item_ids: payload.linked_drive_item_ids,
    });
  } else {
    await todosStore.createTodo({
      title: payload.title,
      description: payload.description,
      priority: payload.priority,
      due_at: payload.due_at,
      remind_at: payload.remind_at,
      repeat_rule: payload.repeat_rule,
      category_id: payload.category_id,
      group_id: payload.group_id,
      tag_ids: payload.tag_ids,
      linked_note_ids: payload.linked_note_ids,
      linked_drive_item_ids: payload.linked_drive_item_ids,
      steps: payload.steps,
    });
  }
  modalOpen.value = false;
  await reloadList();
}

async function handleToggleArchive(todo: Todo) {
  await todosStore.updateTodo(todo.id, { is_archived: !todo.is_archived });
  modalOpen.value = false;
  await reloadList();
}

async function handleDeleteTodo(id: string) {
  if (!window.confirm('确定将这条待办移入回收站吗？')) return;
  await todosStore.deleteTodo(id);
  modalOpen.value = false;
}

async function handleCreateCategory() {
  const name = newCategoryName.value.trim();
  if (!name) return;
  await meta.createCategory(name);
  newCategoryName.value = '';
  showNewCategory.value = false;
}

async function handleDeleteCategory(id: string) {
  if (!window.confirm('删除清单后，其中的待办会保留在全部待办中，确定删除吗？')) return;
  await meta.deleteCategory(id);
  if (selectedCategoryId.value === id) selectedCategoryId.value = null;
}

async function handleCreateGroup() {
  const name = newGroupName.value.trim();
  if (!name) return;
  await meta.createTodoGroup(name, selectedCategoryId.value);
  newGroupName.value = '';
  showNewGroup.value = false;
  groupByMode.value = 'group';
}

async function toggleSectionCollapse(section: TodoSection) {
  if (section.customGroup) {
    await meta.updateTodoGroup(section.customGroup.id, {
      is_collapsed: !section.customGroup.is_collapsed,
    });
  } else {
    localBucketCollapsed[section.key] = !localBucketCollapsed[section.key];
  }
}

async function renameCustomGroup(grp: TodoGroup) {
  const next = window.prompt('输入新的分组名称：', grp.name);
  if (!next || !next.trim() || next.trim() === grp.name) return;
  await meta.updateTodoGroup(grp.id, { name: next.trim() });
}

async function deleteCustomGroup(grp: TodoGroup) {
  if (!window.confirm(`确定删除分组「${grp.name}」吗？组内待办会保留在未分组中。`)) return;
  await meta.deleteTodoGroup(grp.id);
  await reloadList();
}

function toggleExpandSteps(todoId: string) {
  expandedStepTodos[todoId] = !expandedStepTodos[todoId];
}

async function handleToggleInlineStep(todoId: string, stepId: string, isDone: boolean) {
  await todosStore.updateStep(todoId, stepId, { is_done: !isDone });
}

async function handleAddInlineStep(todoId: string) {
  const title = (inlineStepInputs[todoId] ?? '').trim();
  if (!title) return;
  inlineStepInputs[todoId] = '';
  await todosStore.createStep(todoId, title);
  expandedStepTodos[todoId] = true;
}

async function handleDeleteInlineStep(todoId: string, stepId: string) {
  await todosStore.deleteStep(todoId, stepId);
}

function stepProgress(todo: Todo): { done: number; total: number; pct: number } {
  const total = todo.steps.length;
  const done = todo.steps.filter((s) => s.is_done).length;
  return { done, total, pct: total > 0 ? Math.round((done / total) * 100) : 0 };
}

function priorityBadge(priority: number): { label: string; cls: string } | null {
  switch (priority) {
    case 3:
      return {
        label: 'P1',
        cls: 'bg-rose-50 dark:bg-rose-950 text-rose-600 dark:text-rose-400 border-rose-200 dark:border-rose-900',
      };
    case 2:
      return {
        label: 'P2',
        cls: 'bg-amber-50 dark:bg-amber-950 text-amber-600 dark:text-amber-400 border-amber-200 dark:border-amber-900',
      };
    case 1:
      return {
        label: 'P3',
        cls: 'bg-blue-50 dark:bg-blue-950 text-blue-600 dark:text-blue-400 border-blue-200 dark:border-blue-900',
      };
    default:
      return null;
  }
}

function formatRepeatRule(rule: string | null): string | null {
  if (!rule) return null;
  if (rule === 'daily') return '每天';
  if (rule === 'weekly') return '每周';
  if (rule === 'monthly') return '每月';
  if (rule === 'yearly') return '每年';
  if (rule.startsWith('every_n_days:')) return `每 ${rule.split(':')[1]} 天`;
  if (rule.startsWith('weekly:')) return `每周(${rule.split(':')[1]})`;
  return rule;
}

function formatDue(ms: number | null): { text: string; overdue: boolean } | null {
  if (!ms) return null;
  const d = new Date(ms);
  const now = new Date();
  const overdue = ms < now.getTime();
  const hh = d.getHours();
  const mi = d.getMinutes();
  const dateStr = d.toLocaleDateString('zh-CN', { month: '2-digit', day: '2-digit' });
  const text =
    hh === 23 && mi === 59
      ? dateStr
      : `${dateStr} ${String(hh).padStart(2, '0')}:${String(mi).padStart(2, '0')}`;
  return { text, overdue };
}
</script>

<template>
  <AppShell>
    <div class="flex h-full w-full overflow-hidden">
      <div
        v-if="showMobileSidebar"
        class="fixed inset-0 z-40 bg-slate-900/40 md:hidden"
        @click="showMobileSidebar = false"
      />

      <!-- Views & Categories Sidebar -->
      <aside
        class="fixed inset-y-0 left-0 z-50 w-64 bg-white dark:bg-slate-900 border-r border-slate-200 dark:border-slate-800 p-3 flex flex-col justify-between transition-transform md:static md:translate-x-0 md:w-56 shrink-0"
        :class="showMobileSidebar ? 'translate-x-0' : '-translate-x-full'"
      >
        <div class="space-y-5 overflow-y-auto">
          <div class="flex items-center justify-between md:hidden pb-2 border-b border-slate-100 dark:border-slate-800">
            <span class="text-sm font-semibold text-slate-800 dark:text-slate-100">待办视图</span>
            <button type="button" @click="showMobileSidebar = false" class="p-1 text-slate-400">
              <X class="h-4 w-4" />
            </button>
          </div>

          <div class="space-y-1">
            <div class="px-2 text-xs font-semibold text-slate-400">智能视图</div>
            <button
              v-for="v in smartViews"
              :key="v.id"
              type="button"
              @click="selectSmartView(v.id)"
              class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm cursor-pointer"
              :class="
                !selectedCategoryId && activeView === v.id
                  ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400 font-medium'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
            >
              <component :is="v.icon" class="h-4 w-4 shrink-0" />
              <span>{{ v.label }}</span>
            </button>
          </div>

          <div class="space-y-1">
            <div class="flex items-center justify-between px-2 text-xs font-semibold text-slate-400">
              <span>清单分类</span>
              <button
                type="button"
                @click="showNewCategory = !showNewCategory"
                class="p-0.5 hover:text-blue-600 cursor-pointer"
                title="新建清单"
              >
                <FolderPlus class="h-3.5 w-3.5" />
              </button>
            </div>

            <form
              v-if="showNewCategory"
              @submit.prevent="handleCreateCategory"
              class="px-1 py-1 flex gap-1"
            >
              <input
                v-model="newCategoryName"
                type="text"
                placeholder="清单名称"
                class="w-full rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs focus:border-blue-500 focus:outline-none"
              />
              <button
                type="submit"
                class="rounded bg-blue-600 px-2 py-1 text-xs text-white shrink-0 cursor-pointer"
              >
                添加
              </button>
            </form>

            <div
              v-for="cat in meta.categories"
              :key="cat.id"
              class="group flex items-center justify-between rounded-lg px-2.5 py-1.5 text-sm cursor-pointer"
              :class="
                selectedCategoryId === cat.id
                  ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400 font-medium'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
              @click="selectCategory(cat.id)"
            >
              <div class="flex items-center gap-2 min-w-0">
                <span class="h-2.5 w-2.5 rounded-full bg-blue-500 shrink-0" />
                <span class="truncate">{{ cat.name }}</span>
              </div>
              <button
                type="button"
                @click.stop="handleDeleteCategory(cat.id)"
                class="opacity-0 group-hover:opacity-100 p-0.5 text-slate-400 hover:text-rose-600 cursor-pointer"
              >
                <Trash2 class="h-3 w-3" />
              </button>
            </div>
            <p v-if="meta.categories.length === 0" class="px-2.5 text-xs text-slate-400">
              暂无自定义清单
            </p>
          </div>

          <div v-if="meta.tags.length > 0 && !isNoteTasksView" class="space-y-1.5">
            <div class="px-2 text-xs font-semibold text-slate-400">按标签筛选</div>
            <div class="flex flex-wrap gap-1.5 px-2">
              <button
                v-for="tag in meta.tags"
                :key="tag.id"
                type="button"
                @click="
                  selectedTagId = selectedTagId === tag.id ? null : tag.id;
                  showMobileSidebar = false;
                "
                class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs border cursor-pointer"
                :class="
                  selectedTagId === tag.id
                    ? 'border-blue-500 bg-blue-50 dark:bg-blue-950 text-blue-700 dark:text-blue-300'
                    : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300'
                "
              >
                <TagIcon class="h-3 w-3" />
                {{ tag.name }}
              </button>
            </div>
          </div>
        </div>
      </aside>

      <!-- Main Todo / NoteTask Area -->
      <section class="flex-1 min-w-0 flex flex-col h-full bg-slate-50/50 dark:bg-slate-950">
        <div class="bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 px-4 sm:px-6 py-3.5 space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <button
                type="button"
                @click="showMobileSidebar = true"
                class="md:hidden rounded-lg p-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
              >
                <Menu class="h-4.5 w-4.5" />
              </button>
              <h2 class="text-lg font-semibold text-slate-900 dark:text-slate-100">{{ viewTitle }}</h2>
              <span class="text-xs text-slate-400">
                ({{ isNoteTasksView ? todosStore.noteTasks.length : todosStore.todos.length }})
              </span>
            </div>

            <div v-if="!isNoteTasksView" class="flex flex-wrap items-center gap-2">
              <div class="relative hidden sm:block">
                <Search class="absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
                <input
                  v-model="searchQuery"
                  type="search"
                  placeholder="搜索待办..."
                  class="w-36 lg:w-44 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 pl-8 pr-3 py-1.5 text-xs focus:bg-white dark:focus:bg-slate-900 focus:border-blue-500 focus:outline-none"
                />
              </div>

              <!-- Group-by selector -->
              <div class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs">
                <Layers class="h-3.5 w-3.5 text-slate-400" />
                <select
                  v-model="groupByMode"
                  class="bg-transparent text-slate-700 dark:text-slate-200 focus:outline-none cursor-pointer"
                >
                  <option value="group">按分组</option>
                  <option value="priority">按优先级</option>
                  <option value="due">按日期</option>
                  <option value="flat">平铺显示</option>
                </select>
              </div>

              <button
                type="button"
                @click="showNewGroup = !showNewGroup"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-700 cursor-pointer"
              >
                <Plus class="h-3.5 w-3.5" />
                新建分组
              </button>

              <button
                type="button"
                @click="openCreateModal(null)"
                class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer"
                title="新建待办 (Alt+N)"
              >
                <Plus class="h-3.5 w-3.5" />
                详细新建
              </button>
            </div>
          </div>

          <!-- Inline Create Group Form -->
          <form
            v-if="showNewGroup && !isNoteTasksView"
            @submit.prevent="handleCreateGroup"
            class="flex items-center gap-2 rounded-xl border border-blue-200 dark:border-blue-900 bg-blue-50/50 dark:bg-blue-950/30 p-2"
          >
            <input
              v-model="newGroupName"
              type="text"
              placeholder="输入新分组名称（如：进行中 / 本周优先 / 阻塞等待）..."
              class="flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
            />
            <button
              type="submit"
              class="rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer"
            >
              创建分组
            </button>
            <button
              type="button"
              @click="showNewGroup = false"
              class="rounded-lg px-2 py-1.5 text-xs text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
            >
              取消
            </button>
          </form>

          <form v-if="!isNoteTasksView" @submit.prevent="handleQuickAdd(null)" class="flex items-center gap-2">
            <input
              v-model="quickTitle"
              type="text"
              placeholder="快速添加待办，按回车提交..."
              class="flex-1 rounded-xl border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-3.5 py-2 text-sm text-slate-900 dark:text-slate-100 focus:bg-white dark:focus:bg-slate-900 focus:border-blue-500 focus:outline-none"
            />
            <button
              type="submit"
              class="rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3.5 py-2 text-sm font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-700 cursor-pointer shrink-0"
            >
              添加
            </button>
          </form>

          <p v-else class="text-xs text-slate-500 dark:text-slate-400">
            自动汇总所有 Markdown 笔记中的 <code>- [ ]</code> 任务项，勾选状态会直接同步回写原笔记。
          </p>
        </div>

        <!-- Note Tasks View -->
        <div v-if="isNoteTasksView" class="flex-1 overflow-y-auto p-3 sm:p-5 space-y-2">
          <div v-if="todosStore.loading" class="py-12 text-center text-xs text-slate-400">加载中...</div>
          <div
            v-else-if="todosStore.noteTasks.length === 0"
            class="py-16 text-center text-sm text-slate-400"
          >
            笔记中暂未检测到 <code>- [ ]</code> 任务项
          </div>

          <div
            v-for="task in todosStore.noteTasks"
            :key="task.id"
            class="flex items-start gap-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-3.5 py-3"
          >
            <button
              type="button"
              @click="handleToggleNoteTask(task)"
              class="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full border transition-colors cursor-pointer"
              :class="
                task.is_done
                  ? 'border-blue-600 bg-blue-600 text-white'
                  : 'border-slate-300 dark:border-slate-600 hover:border-blue-500'
              "
            >
              <Check v-if="task.is_done" class="h-3.5 w-3.5" />
            </button>
            <div class="flex-1 min-w-0 space-y-1">
              <p
                class="text-sm font-medium"
                :class="task.is_done ? 'line-through text-slate-400' : 'text-slate-900 dark:text-slate-100'"
              >
                {{ task.content }}
              </p>
              <button
                type="button"
                @click="jumpToNote(task.note_id)"
                class="inline-flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-slate-600 dark:text-slate-300 hover:text-blue-600 cursor-pointer"
              >
                <FileText class="h-3 w-3" />
                <span>{{ task.note_title || '无标题笔记' }} · 第 {{ task.line_number }} 行</span>
              </button>
            </div>
          </div>
        </div>

        <!-- Grouped / Flat Todos Area -->
        <div v-else class="flex-1 overflow-y-auto p-3 sm:p-5 space-y-5">
          <div
            v-if="todosStore.loading && todosStore.todos.length === 0"
            class="py-12 text-center text-xs text-slate-400"
          >
            加载中...
          </div>
          <div
            v-else-if="todosStore.todos.length === 0 && visibleGroups.length === 0"
            class="py-16 text-center text-sm text-slate-400"
          >
            当前视图暂无待办事项
          </div>

          <div v-for="section in groupedSections" :key="section.key" class="space-y-2">
            <!-- Section Header (hidden only in flat mode) -->
            <div
              v-if="section.label"
              class="flex items-center justify-between px-1 py-1 group/sec"
            >
              <button
                type="button"
                @click="toggleSectionCollapse(section)"
                class="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100 cursor-pointer"
              >
                <ChevronRight v-if="section.collapsed" class="h-4 w-4 text-slate-400" />
                <ChevronDown v-else class="h-4 w-4 text-slate-400" />
                <span>{{ section.label }}</span>
                <span class="rounded-full bg-slate-200/70 dark:bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-500">
                  {{ section.items.length }}
                </span>
              </button>

              <div v-if="section.customGroup" class="flex items-center gap-1">
                <button
                  type="button"
                  @click="openCreateModal(section.customGroup.id)"
                  class="rounded p-1 text-slate-400 hover:bg-slate-200/60 dark:hover:bg-slate-800 hover:text-blue-600 cursor-pointer"
                  title="在此分组详细新建待办"
                >
                  <Plus class="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  @click="renameCustomGroup(section.customGroup)"
                  class="rounded p-1 text-slate-400 hover:bg-slate-200/60 dark:hover:bg-slate-800 hover:text-slate-700 cursor-pointer"
                  title="重命名分组"
                >
                  <Pencil class="h-3 w-3" />
                </button>
                <button
                  type="button"
                  @click="deleteCustomGroup(section.customGroup)"
                  class="rounded p-1 text-slate-400 hover:bg-rose-50 dark:hover:bg-rose-950/50 hover:text-rose-600 cursor-pointer"
                  title="删除分组"
                >
                  <Trash2 class="h-3 w-3" />
                </button>
              </div>
            </div>

            <div v-show="!section.collapsed" class="space-y-2">
              <div
                v-for="todo in section.items"
                :key="todo.id"
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 hover:border-blue-300 dark:hover:border-blue-700 transition-all"
              >
                <div
                  class="flex items-start gap-3 px-3.5 py-3 cursor-pointer"
                  @click="openEditModal(todo)"
                >
                  <button
                    type="button"
                    @click.stop="toggleStatus(todo)"
                    class="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full border transition-colors cursor-pointer"
                    :class="
                      todo.status === 'done'
                        ? 'border-blue-600 bg-blue-600 text-white'
                        : 'border-slate-300 dark:border-slate-600 hover:border-blue-500'
                    "
                    aria-label="切换完成状态"
                  >
                    <Check v-if="todo.status === 'done'" class="h-3.5 w-3.5" />
                  </button>

                  <div class="flex-1 min-w-0 space-y-1">
                    <div class="flex items-center justify-between gap-2">
                      <span
                        class="text-sm font-medium"
                        :class="
                          todo.status === 'done'
                            ? 'line-through text-slate-400'
                            : 'text-slate-900 dark:text-slate-100'
                        "
                      >
                        {{ todo.title }}
                      </span>

                      <div class="flex items-center gap-1.5 shrink-0">
                        <button
                          type="button"
                          @click.stop="toggleExpandSteps(todo.id)"
                          class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] transition-colors cursor-pointer"
                          :class="
                            todo.steps.length > 0
                              ? 'bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:text-blue-600'
                              : 'text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-600'
                          "
                          title="展开/收起子步骤"
                        >
                          <ListChecks class="h-3 w-3" />
                          <span v-if="todo.steps.length > 0">
                            {{ stepProgress(todo).done }}/{{ stepProgress(todo).total }}
                          </span>
                          <span v-else>子步骤</span>
                        </button>

                        <span
                          v-if="priorityBadge(todo.priority)"
                          class="rounded border px-1.5 py-0.5 text-[10px] font-semibold"
                          :class="priorityBadge(todo.priority)!.cls"
                        >
                          {{ priorityBadge(todo.priority)!.label }}
                        </span>
                      </div>
                    </div>

                    <p v-if="todo.description" class="text-xs text-slate-500 dark:text-slate-400 line-clamp-1">
                      {{ todo.description }}
                    </p>

                    <!-- Mini Progress Bar when steps exist -->
                    <div v-if="todo.steps.length > 0" class="w-36 h-1 rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden">
                      <div
                        class="h-full bg-blue-600 transition-all"
                        :style="{ width: `${stepProgress(todo).pct}%` }"
                      />
                    </div>

                    <div class="flex flex-wrap items-center gap-2 pt-0.5 text-[11px]">
                      <span
                        v-if="formatDue(todo.due_at)"
                        :class="
                          formatDue(todo.due_at)!.overdue && todo.status === 'pending'
                            ? 'text-rose-600 font-medium'
                            : 'text-slate-500 dark:text-slate-400'
                        "
                      >
                        截止 {{ formatDue(todo.due_at)!.text }}
                      </span>

                      <span
                        v-if="formatRepeatRule(todo.repeat_rule)"
                        class="inline-flex items-center gap-0.5 rounded bg-indigo-50 dark:bg-indigo-950/60 px-1.5 py-0.5 text-indigo-600 dark:text-indigo-300"
                      >
                        <Repeat class="h-2.5 w-2.5" />
                        {{ formatRepeatRule(todo.repeat_rule) }}
                      </span>

                      <span
                        v-if="todo.category_id"
                        class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-slate-600 dark:text-slate-300"
                      >
                        {{ meta.categories.find((c) => c.id === todo.category_id)?.name ?? '清单' }}
                      </span>

                      <span
                        v-for="tag in todo.tags"
                        :key="tag.id"
                        class="rounded bg-blue-50 dark:bg-blue-950 px-1.5 py-0.5 text-blue-700 dark:text-blue-300"
                      >
                        #{{ tag.name }}
                      </span>

                      <button
                        v-for="ln in todo.linked_notes"
                        :key="ln.id"
                        type="button"
                        @click.stop="jumpToNote(ln.id)"
                        class="inline-flex items-center gap-1 rounded bg-emerald-50 dark:bg-emerald-950/60 px-1.5 py-0.5 text-emerald-700 dark:text-emerald-300 hover:underline cursor-pointer"
                      >
                        <FileText class="h-2.5 w-2.5" />
                        {{ ln.title || '无标题笔记' }}
                      </button>
                    </div>
                  </div>
                </div>

                <!-- Expandable Inline Sub-steps Drawer -->
                <div
                  v-if="expandedStepTodos[todo.id]"
                  class="border-t border-slate-100 dark:border-slate-800 bg-slate-50/60 dark:bg-slate-950/40 px-4 py-2.5 pl-11 space-y-1.5"
                  @click.stop
                >
                  <div
                    v-for="step in todo.steps"
                    :key="step.id"
                    class="flex items-center justify-between gap-2 text-xs"
                  >
                    <label class="flex items-center gap-2 min-w-0 flex-1 cursor-pointer">
                      <input
                        type="checkbox"
                        :checked="step.is_done"
                        @change="handleToggleInlineStep(todo.id, step.id, step.is_done)"
                        class="accent-blue-600 h-3.5 w-3.5"
                      />
                      <span
                        class="truncate"
                        :class="
                          step.is_done
                            ? 'line-through text-slate-400'
                            : 'text-slate-700 dark:text-slate-200'
                        "
                      >
                        {{ step.title }}
                      </span>
                    </label>
                    <button
                      type="button"
                      @click="handleDeleteInlineStep(todo.id, step.id)"
                      class="p-0.5 text-slate-400 hover:text-rose-600 cursor-pointer"
                      title="删除子步骤"
                    >
                      <X class="h-3 w-3" />
                    </button>
                  </div>

                  <form @submit.prevent="handleAddInlineStep(todo.id)" class="flex items-center gap-1.5 pt-1">
                    <input
                      v-model="inlineStepInputs[todo.id]"
                      type="text"
                      placeholder="输入子步骤按回车添加..."
                      class="flex-1 rounded-md border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1 text-xs focus:border-blue-500 focus:outline-none"
                    />
                    <button
                      type="submit"
                      class="rounded-md bg-blue-600 px-2.5 py-1 text-[11px] text-white hover:bg-blue-700 cursor-pointer"
                    >
                      添加
                    </button>
                  </form>
                </div>
              </div>

              <!-- Quick add directly inside custom group -->
              <form
                v-if="section.customGroup"
                @submit.prevent="handleQuickAdd(section.customGroup.id)"
                class="flex items-center gap-2 pl-2"
              >
                <input
                  v-model="groupQuickInputs[section.customGroup.id]"
                  type="text"
                  :placeholder="`+ 在「${section.label}」中添加待办...`"
                  class="flex-1 rounded-lg border border-dashed border-slate-300 dark:border-slate-700 bg-transparent px-3 py-1.5 text-xs focus:border-blue-500 focus:bg-white dark:focus:bg-slate-900 focus:outline-none"
                />
              </form>
            </div>
          </div>
        </div>
      </section>
    </div>

    <TodoModal
      :open="modalOpen"
      :todo="editingTodo"
      :categories="meta.categories"
      :groups="meta.todoGroups"
      :tags="meta.tags"
      :default-category-id="selectedCategoryId"
      :default-group-id="modalDefaultGroupId"
      @close="modalOpen = false"
      @save="handleSaveModal"
      @toggle-archive="handleToggleArchive"
      @delete="handleDeleteTodo"
    />
  </AppShell>
</template>
