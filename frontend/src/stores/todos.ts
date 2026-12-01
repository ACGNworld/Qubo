import { defineStore } from 'pinia';
import { ref } from 'vue';
import { api } from '@/api/client';
import type { NoteTask, Todo, TodoStatus } from '@/types/api';

export type TodoView = 'inbox' | 'today' | 'upcoming' | 'all' | 'completed' | 'from_notes' | 'archived';

export interface TodoFilters {
  view?: TodoView;
  category_id?: string | null;
  tag_id?: string | null;
  priority?: number | null;
  archived?: boolean;
  q?: string;
}

export const useTodosStore = defineStore('todos', () => {
  const todos = ref<Todo[]>([]);
  const noteTasks = ref<NoteTask[]>([]);
  const loading = ref(false);

  async function fetchTodos(filters: TodoFilters = {}) {
    loading.value = true;
    try {
      const params = new URLSearchParams();
      if (filters.view && filters.view !== 'from_notes' && filters.view !== 'archived') {
        params.set('view', filters.view);
      }
      if (filters.archived !== undefined) {
        params.set('archived', String(filters.archived));
      } else if (filters.view === 'archived') {
        params.set('archived', 'true');
      }
      if (filters.category_id) params.set('category_id', filters.category_id);
      if (filters.tag_id) params.set('tag_id', filters.tag_id);
      if (filters.priority !== undefined && filters.priority !== null) {
        params.set('priority', String(filters.priority));
      }
      if (filters.q?.trim()) params.set('q', filters.q.trim());
      params.set('tz_offset_minutes', String(-new Date().getTimezoneOffset()));

      todos.value = await api.get<Todo[]>(`/todos?${params.toString()}`);
    } finally {
      loading.value = false;
    }
  }

  async function fetchNoteTasks() {
    loading.value = true;
    try {
      noteTasks.value = await api.get<NoteTask[]>('/note-tasks');
    } finally {
      loading.value = false;
    }
  }

  async function toggleNoteTask(id: string, isDone: boolean) {
    const updated = await api.patch<NoteTask>(`/note-tasks/${id}`, { is_done: isDone });
    const idx = noteTasks.value.findIndex((t) => t.id === id);
    if (idx !== -1) {
      noteTasks.value[idx] = updated;
    }
    return updated;
  }

  async function createTodo(payload: {
    title: string;
    description?: string;
    priority?: number;
    due_at?: number | null;
    remind_at?: number | null;
    repeat_rule?: string | null;
    category_id?: string | null;
    tag_ids?: string[];
    linked_note_ids?: string[];
  }) {
    const todo = await api.post<Todo>('/todos', payload);
    todos.value.unshift(todo);
    return todo;
  }

  async function updateTodo(
    id: string,
    payload: {
      title?: string;
      description?: string;
      status?: TodoStatus;
      priority?: number;
      due_at?: number | null;
      remind_at?: number | null;
      repeat_rule?: string | null;
      category_id?: string | null;
      is_archived?: boolean;
      tag_ids?: string[];
      linked_note_ids?: string[];
      expected_version?: number;
    },
  ) {
    const updated = await api.patch<Todo>(`/todos/${id}`, payload);
    const idx = todos.value.findIndex((t) => t.id === id);
    if (idx !== -1) {
      todos.value[idx] = updated;
    }
    return updated;
  }

  async function deleteTodo(id: string) {
    await api.delete(`/todos/${id}`);
    todos.value = todos.value.filter((t) => t.id !== id);
  }

  return {
    todos,
    noteTasks,
    loading,
    fetchTodos,
    fetchNoteTasks,
    toggleNoteTask,
    createTodo,
    updateTodo,
    deleteTodo,
  };
});
