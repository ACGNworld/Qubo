import { defineStore } from 'pinia';
import { ref } from 'vue';
import { api } from '@/api/client';
import type { Folder, Tag, TodoCategory } from '@/types/api';

export const useMetaStore = defineStore('meta', () => {
  const folders = ref<Folder[]>([]);
  const tags = ref<Tag[]>([]);
  const categories = ref<TodoCategory[]>([]);

  async function fetchAll() {
    const [f, t, c] = await Promise.all([
      api.get<Folder[]>('/folders'),
      api.get<Tag[]>('/tags'),
      api.get<TodoCategory[]>('/todo-categories'),
    ]);
    folders.value = f;
    tags.value = t;
    categories.value = c;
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
  }

  return {
    folders,
    tags,
    categories,
    fetchAll,
    createFolder,
    renameFolder,
    deleteFolder,
    createTag,
    deleteTag,
    createCategory,
    deleteCategory,
  };
});
