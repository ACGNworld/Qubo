import { defineStore } from 'pinia';
import { ref } from 'vue';
import { api } from '@/api/client';
import type { Note } from '@/types/api';

export interface NoteFilters {
  folder_id?: string | null;
  tag_id?: string | null;
  archived?: boolean;
  q?: string;
  sort?: 'updated' | 'created';
}

export const useNotesStore = defineStore('notes', () => {
  const notes = ref<Note[]>([]);
  const loading = ref(false);
  const activeNoteId = ref<string | null>(null);

  async function fetchNotes(filters: NoteFilters = {}) {
    loading.value = true;
    try {
      const params = new URLSearchParams();
      if (filters.folder_id) params.set('folder_id', filters.folder_id);
      if (filters.tag_id) params.set('tag_id', filters.tag_id);
      if (filters.archived !== undefined) params.set('archived', String(filters.archived));
      if (filters.q?.trim()) params.set('q', filters.q.trim());
      if (filters.sort) params.set('sort', filters.sort);
      const qs = params.toString();
      notes.value = await api.get<Note[]>(`/notes${qs ? `?${qs}` : ''}`);
    } finally {
      loading.value = false;
    }
  }

  async function createNote(payload: {
    title?: string;
    content_md?: string;
    folder_id?: string | null;
    tag_ids?: string[];
  }) {
    const note = await api.post<Note>('/notes', payload);
    notes.value.unshift(note);
    activeNoteId.value = note.id;
    return note;
  }

  async function updateNote(
    id: string,
    payload: {
      title?: string;
      content_md?: string;
      folder_id?: string | null;
      is_pinned?: boolean;
      is_archived?: boolean;
      tag_ids?: string[];
      expected_version?: number;
    },
  ) {
    const updated = await api.patch<Note>(`/notes/${id}`, payload);
    const idx = notes.value.findIndex((n) => n.id === id);
    if (idx !== -1) {
      notes.value[idx] = updated;
    } else {
      notes.value.unshift(updated);
    }
    return updated;
  }

  async function deleteNote(id: string) {
    await api.delete(`/notes/${id}`);
    notes.value = notes.value.filter((n) => n.id !== id);
    if (activeNoteId.value === id) {
      activeNoteId.value = notes.value[0]?.id ?? null;
    }
  }

  return {
    notes,
    loading,
    activeNoteId,
    fetchNotes,
    createNote,
    updateNote,
    deleteNote,
  };
});
