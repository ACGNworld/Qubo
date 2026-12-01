import { defineStore } from 'pinia';
import { ref } from 'vue';
import { api } from '@/api/client';
import type { Folder, Tag, TodoCategory, TodoGroup } from '@/types/api';

export const useMetaStore = defineStore('meta', () => {
  const folders = ref<Folder[]>([]);
  const tags = ref<Tag[]>([]);
  const categories = ref<TodoCategory[]>([]);
  const todoGroups = ref<TodoGroup[]>([]);

  async function fetchAll() {
    const [f, t, c, g] = await Promise.all([
      api.get<Folder[]>('/folders'),
      api.get<Tag[]>('/tags'),
      api.get<TodoCategory[]>('/todo-categories'),
      api.get<TodoGroup[]>('/todo-groups'),
    ]);
    folders.value = f;
    tags.value = t;
    categories.value = c;
    todoGroups.value = g;
  }

  async function createFolder(name: string) {
    const item = await api.post<Folder>('/folders', { name });
    folders.value.push(item);
    return item;
  }

  async function renameFolder(id: string, name: string) {
    const updated = await api.patch<Folder>(`/folders/${id}`, { name });
    const idx = folders.value.findIndex((f) => f.id === id);
    if (idx !== -1) folders.value[idx] = updated;
    return updated;
  }

  async function deleteFolder(id: string) {
    await api.delete(`/folders/${id}`);
    folders.value = folders.value.filter((f) => f.id !== id);
  }

  async function createTag(name: string, color?: string) {
    const item = await api.post<Tag>('/tags', { name, color });
    tags.value.push(item);
    tags.value.sort((a, b) => a.name.localeCompare(b.name, 'zh-CN'));
    return item;
  }

  async function deleteTag(id: string) {
    await api.delete(`/tags/${id}`);
    tags.value = tags.value.filter((t) => t.id !== id);
  }

  async function createCategory(name: string, color?: string) {
    const item = await api.post<TodoCategory>('/todo-categories', { name, color });
    categories.value.push(item);
    return item;
  }

  async function deleteCategory(id: string) {
    await api.delete(`/todo-categories/${id}`);
    categories.value = categories.value.filter((c) => c.id !== id);
    todoGroups.value = todoGroups.value.filter((g) => g.category_id !== id);
  }

  async function createTodoGroup(name: string, categoryId: string | null = null) {
    const item = await api.post<TodoGroup>('/todo-groups', {
      name,
      category_id: categoryId,
    });
    todoGroups.value.push(item);
    return item;
  }

  async function updateTodoGroup(
    id: string,
    patch: {
      name?: string;
      category_id?: string | null;
      sort_order?: number;
      is_collapsed?: boolean;
    },
  ) {
    const updated = await api.patch<TodoGroup>(`/todo-groups/${id}`, patch);
    const idx = todoGroups.value.findIndex((g) => g.id === id);
    if (idx !== -1) todoGroups.value[idx] = updated;
    return updated;
  }

  async function deleteTodoGroup(id: string) {
    await api.delete(`/todo-groups/${id}`);
    todoGroups.value = todoGroups.value.filter((g) => g.id !== id);
  }

  return {
    folders,
    tags,
    categories,
    todoGroups,
    fetchAll,
    createFolder,
    renameFolder,
    deleteFolder,
    createTag,
    deleteTag,
    createCategory,
    deleteCategory,
    createTodoGroup,
    updateTodoGroup,
    deleteTodoGroup,
  };
});
