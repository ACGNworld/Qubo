<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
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
  Repeat,
  Link2,
  Menu,
  X,
} from 'lucide-vue-next';
import AppShell from '@/components/AppShell.vue';
import TodoModal from '@/components/TodoModal.vue';
import { useMetaStore } from '@/stores/meta';
import { useTodosStore, type TodoView } from '@/stores/todos';
import type { NoteTask, Todo } from '@/types/api';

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

const newCategoryName = ref('');
const showNewCategory = ref(false);

const modalOpen = ref(false);
const editingTodo = ref<Todo | null>(null);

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

const viewTitle = computed(() => {
  if (selectedCategoryId.value) {
    return meta.categories.find((c) => c.id === selectedCategoryId.value)?.name ?? '清单';
  }
  return smartViews.find((v) => v.id === activeView.value)?.label ?? '待办';
});

async function reloadTodos() {
  if (!selectedCategoryId.value && activeView.value === 'from_notes') {
    await todosStore.fetchNoteTasks();
    return;
  }
  await todosStore.fetchTodos({
    view: selectedCategoryId.value ? 'all' : activeView.value,
    category_id: selectedCategoryId.value,
    tag_id: selectedTagId.value,
    archived: activeView.value === 'archived',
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

onMounted(async () => {
  if (route.query.todo_id) {
    activeView.value = route.query.archived === '1' ? 'archived' : 'all';
  }
  await meta.fetchAll();
  await reloadTodos();
});

watch(
  () => route.query.todo_id,
  (tid) => {
    if (typeof tid === 'string' && tid) {
      activeView.value = route.query.archived === '1' ? 'archived' : 'all';
      void reloadTodos();
    }
  },
);

watch([activeView, selectedCategoryId, selectedTagId], () => {
  void reloadTodos();
});

watch(searchQuery, () => {
  if (searchTimer) clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    void reloadTodos();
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

async function handleQuickAdd() {
  const title = quickTitle.value.trim();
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
    tag_ids: selectedTagId.value ? [selectedTagId.value] : [],
  });
  quickTitle.value = '';
  if (activeView.value === 'completed' || activeView.value === 'from_notes' || activeView.value === 'archived') {
    activeView.value = 'all';
  }
}

async function toggleStatus(todo: Todo) {
  const nextStatus = todo.status === 'done' ? 'pending' : 'done';
  await todosStore.updateTodo(todo.id, { status: nextStatus });
  await reloadTodos();
}

async function handleToggleNoteTask(task: NoteTask) {
  await todosStore.toggleNoteTask(task.id, !task.is_done);
}

function openCreateModal() {
  editingTodo.value = null;
  modalOpen.value = true;
}

function openEditModal(todo: Todo) {
  editingTodo.value = todo;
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
  tag_ids: string[];
  linked_note_ids: string[];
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
      tag_ids: payload.tag_ids,
      linked_note_ids: payload.linked_note_ids,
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
      tag_ids: payload.tag_ids,
      linked_note_ids: payload.linked_note_ids,
    });
  }
  modalOpen.value = false;
  await reloadTodos();
}

async function handleToggleArchive(todo: Todo) {
  await todosStore.updateTodo(todo.id, { is_archived: !todo.is_archived });
  modalOpen.value = false;
  await reloadTodos();
}

async function handleDeleteTodo(id: string) {
  if (!window.confirm('确定将该待办移入回收站吗？')) return;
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

function priorityBadge(priority: number): { label: string; cls: string } | null {
  switch (priority) {
    case 3:
      return { label: 'P1', cls: 'bg-rose-50 dark:bg-rose-950 text-rose-600 border-rose-200 dark:border-rose-900' };
    case 2:
      return { label: 'P2', cls: 'bg-amber-50 dark:bg-amber-950 text-amber-600 border-amber-200 dark:border-amber-900' };
    case 1:
      return { label: 'P3', cls: 'bg-blue-50 dark:bg-blue-950 text-blue-600 border-blue-200 dark:border-blue-900' };
    default:
      return null;
  }
}

function formatRepeat(rule: string | null): string {
  if (!rule) return '';
  if (rule === 'daily') return '每天';
  if (rule === 'weekly') return '每周';
  if (rule === 'monthly') return '每月';
  if (rule === 'yearly') return '每年';
  if (rule.startsWith('every_n_days:')) return `每 ${rule.split(':')[1]} 天`;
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
        class="fixed inset-0 z-40 bg-slate-900/35 md:hidden"
        @click="showMobileSidebar = false"
      />

      <aside
        class="fixed inset-y-0 left-0 z-50 w-64 bg-white dark:bg-slate-900 border-r border-slate-200 dark:border-slate-800 p-3 flex flex-col justify-between transition-transform md:static md:translate-x-0 md:w-56 shrink-0"
        :class="showMobileSidebar ? 'translate-x-0' : '-translate-x-full'"
      >
        <div class="space-y-5 overflow-y-auto">
          <div class="flex items-center justify-between md:hidden pb-2 border-b border-slate-100 dark:border-slate-800">
            <span class="text-sm font-semibold">待办视图</span>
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
                class="w-full rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-xs focus:outline-none"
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

          <div v-if="meta.tags.length > 0 && activeView !== 'from_notes'" class="space-y-1.5">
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

      <!-- Main Todo List Area -->
      <section class="flex-1 min-w-0 flex flex-col h-full bg-slate-50/50 dark:bg-slate-950">
        <div class="bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 px-4 sm:px-6 py-3.5 space-y-3">
          <div class="flex items-center justify-between gap-3">
            <div class="flex items-center gap-2">
              <button
                type="button"
                @click="showMobileSidebar = true"
                class="md:hidden rounded-lg p-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
              >
                <Menu class="h-4.5 w-4.5" />
              </button>
              <h2 class="text-lg font-semibold">{{ viewTitle }}</h2>
              <span class="text-xs text-slate-400">
                ({{ activeView === 'from_notes' && !selectedCategoryId ? todosStore.noteTasks.length : todosStore.todos.length }})
              </span>
            </div>

            <div class="flex items-center gap-2">
              <div v-if="activeView !== 'from_notes'" class="relative hidden sm:block">
                <Search class="absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
                <input
                  v-model="searchQuery"
                  type="search"
                  placeholder="搜索待办..."
                  class="w-44 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 pl-8 pr-3 py-1.5 text-xs focus:bg-white dark:focus:bg-slate-900 focus:border-blue-500 focus:outline-none"
                />
              </div>
              <button
                type="button"
                @click="openCreateModal"
                class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer"
              >
                <Plus class="h-3.5 w-3.5" />
                详细新建
              </button>
            </div>
          </div>

          <form
            v-if="activeView !== 'from_notes' && activeView !== 'archived'"
            @submit.prevent="handleQuickAdd"
            class="flex items-center gap-2"
          >
            <input
              v-model="quickTitle"
              type="text"
              placeholder="快速添加待办，按回车提交..."
              class="flex-1 rounded-xl border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 px-3.5 py-2 text-sm focus:bg-white dark:focus:bg-slate-900 focus:border-blue-500 focus:outline-none"
            />
            <button
              type="submit"
              class="rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3.5 py-2 text-sm font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-700 cursor-pointer shrink-0"
            >
              添加
            </button>
          </form>
        </div>

        <!-- From-Notes Tasks View -->
        <div
          v-if="!selectedCategoryId && activeView === 'from_notes'"
          class="flex-1 overflow-y-auto p-3 sm:p-5 space-y-2"
        >
          <div v-if="todosStore.loading" class="py-12 text-center text-xs text-slate-400">加载中...</div>
          <div
            v-else-if="todosStore.noteTasks.length === 0"
            class="py-16 text-center text-sm text-slate-400"
          >
            在任意 Markdown 笔记中写入 <code>- [ ] 任务内容</code>，会自动汇总到这里
          </div>

          <div
            v-for="task in todosStore.noteTasks"
            :key="task.id"
            class="flex items-start gap-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-3.5 py-3"
          >
            <button
              type="button"
              @click="handleToggleNoteTask(task)"
              class="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded border transition-colors cursor-pointer"
              :class="
                task.is_done
                  ? 'border-blue-600 bg-blue-600 text-white'
                  : 'border-slate-300 dark:border-slate-600 hover:border-blue-500'
              "
            >
              <Check v-if="task.is_done" class="h-3.5 w-3.5" />
            </button>
            <div class="flex-1 min-w-0">
              <p
                class="text-sm font-medium"
                :class="task.is_done ? 'line-through text-slate-400' : 'text-slate-900 dark:text-slate-100'"
              >
                {{ task.content }}
              </p>
              <button
                type="button"
                @click="router.push({ path: '/notes', query: { note_id: task.note_id } })"
                class="mt-1 inline-flex items-center gap-1 text-[11px] text-blue-600 dark:text-blue-400 hover:underline cursor-pointer"
              >
                来自笔记：{{ task.note_title || '无标题笔记' }} (第 {{ task.line_number }} 行)
              </button>
            </div>
          </div>
        </div>

        <!-- Standard Todos View -->
        <div v-else class="flex-1 overflow-y-auto p-3 sm:p-5 space-y-2">
          <div
            v-if="todosStore.loading && todosStore.todos.length === 0"
            class="py-12 text-center text-xs text-slate-400"
          >
            加载中...
          </div>
          <div
            v-else-if="todosStore.todos.length === 0"
            class="py-16 text-center text-sm text-slate-400"
          >
            当前视图暂无待办事项
          </div>

          <div
            v-for="todo in todosStore.todos"
            :key="todo.id"
            class="group flex items-start gap-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 px-3.5 py-3 hover:border-blue-300 dark:hover:border-blue-700 transition-all cursor-pointer"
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

                <span
                  v-if="priorityBadge(todo.priority)"
                  class="rounded border px-1.5 py-0.5 text-[10px] font-semibold shrink-0"
                  :class="priorityBadge(todo.priority)!.cls"
                >
                  {{ priorityBadge(todo.priority)!.label }}
                </span>
              </div>

              <p v-if="todo.description" class="text-xs text-slate-500 dark:text-slate-400 line-clamp-1">
                {{ todo.description }}
              </p>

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
                  v-if="todo.repeat_rule"
                  class="inline-flex items-center gap-0.5 rounded bg-violet-50 dark:bg-violet-950/60 px-1.5 py-0.5 text-violet-600 dark:text-violet-300"
                >
                  <Repeat class="h-3 w-3" />
                  {{ formatRepeat(todo.repeat_rule) }}
                </span>

                <span
                  v-if="todo.category_id"
                  class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-slate-600 dark:text-slate-300"
                >
                  {{ meta.categories.find((c) => c.id === todo.category_id)?.name ?? '清单' }}
                </span>

                <button
                  v-for="ln in todo.linked_notes"
                  :key="ln.id"
                  type="button"
                  @click.stop="router.push({ path: '/notes', query: { note_id: ln.id } })"
                  class="inline-flex items-center gap-0.5 rounded bg-emerald-50 dark:bg-emerald-950/60 px-1.5 py-0.5 text-emerald-700 dark:text-emerald-300 hover:underline cursor-pointer"
                >
                  <Link2 class="h-3 w-3" />
                  {{ ln.title || '关联笔记' }}
                </button>

                <span
                  v-for="tag in todo.tags"
                  :key="tag.id"
                  class="rounded bg-blue-50 dark:bg-blue-950 px-1.5 py-0.5 text-blue-700 dark:text-blue-300"
                >
                  #{{ tag.name }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </section>
    </div>

    <TodoModal
      :open="modalOpen"
      :todo="editingTodo"
      :categories="meta.categories"
      :tags="meta.tags"
      @close="modalOpen = false"
      @save="handleSaveModal"
      @toggle-archive="handleToggleArchive"
      @delete="handleDeleteTodo"
    />
  </AppShell>
</template>
