import { defineStore } from 'pinia';
import { ref } from 'vue';
import { api } from '@/api/client';
import type {
  DriveBreadcrumb,
  DriveFolderTreeNode,
  DriveItem,
  DriveListResponse,
  DriveQuota,
  DriveShare,
} from '@/types/api';
import { uploadDriveFileWithProgress } from '@/utils/drive';

export interface UploadTask {
  id: string;
  filename: string;
  size: number;
  loaded: number;
  percent: number;
  status: 'uploading' | 'done' | 'error' | 'aborted';
  error?: string;
  xhr?: XMLHttpRequest;
}

export const useDriveStore = defineStore('drive', () => {
  const items = ref<DriveItem[]>([]);
  const breadcrumbs = ref<DriveBreadcrumb[]>([]);
  const currentParentId = ref<string | null>(null);
  const folderTree = ref<DriveFolderTreeNode[]>([]);
  const quota = ref<DriveQuota | null>(null);
  const shares = ref<DriveShare[]>([]);
  const loading = ref(false);
  const uploadTasks = ref<UploadTask[]>([]);

  async function fetchQuota() {
    quota.value = await api.get<DriveQuota>('/drive/quota');
    return quota.value;
  }

  async function fetchFolderTree() {
    folderTree.value = await api.get<DriveFolderTreeNode[]>('/drive/folders/tree');
    return folderTree.value;
  }

  async function fetchItems(params?: {
    parent_id?: string | null;
    category?: string;
    q?: string;
    sort?: string;
    order?: string;
  }) {
    loading.value = true;
    try {
      const sp = new URLSearchParams();
      if (params?.parent_id) sp.set('parent_id', params.parent_id);
      if (params?.category && params.category !== 'all') sp.set('category', params.category);
      if (params?.q?.trim()) sp.set('q', params.q.trim());
      if (params?.sort) sp.set('sort', params.sort);
      if (params?.order) sp.set('order', params.order);

      const qs = sp.toString();
      const res = await api.get<DriveListResponse>(`/drive/items${qs ? `?${qs}` : ''}`);
      currentParentId.value = res.parent_id;
      breadcrumbs.value = res.breadcrumbs;
      items.value = res.items;
      return res;
    } finally {
      loading.value = false;
    }
  }

  async function fetchShares() {
    shares.value = await api.get<DriveShare[]>('/drive/shares');
    return shares.value;
  }

  async function createFolder(name: string, parentId: string | null) {
    const created = await api.post<DriveItem>('/drive/folders', {
      name,
      parent_id: parentId,
    });
    await fetchFolderTree();
    await fetchQuota();
    return created;
  }

  async function renameItem(id: string, name: string) {
    const updated = await api.patch<DriveItem>(`/drive/items/${id}`, { name });
    const idx = items.value.findIndex((x) => x.id === id);
    if (idx !== -1) items.value[idx] = updated;
    if (updated.item_type === 'folder') {
      await fetchFolderTree();
    }
    return updated;
  }

  async function moveItems(ids: string[], targetParentId: string | null) {
    await api.post('/drive/items/batch/move', {
      ids,
      target_parent_id: targetParentId,
      conflict_policy: 'rename',
    });
    await fetchFolderTree();
  }

  async function deleteItems(ids: string[]) {
    if (ids.length === 1) {
      await api.delete(`/drive/items/${ids[0]}`);
    } else if (ids.length > 1) {
      await api.post('/drive/items/batch/delete', { ids });
    }
    items.value = items.value.filter((x) => !ids.includes(x.id));
    await Promise.all([fetchFolderTree(), fetchQuota()]);
  }

  async function uploadFiles(
    files: FileList | File[],
    parentId: string | null,
    onAllDone?: () => void | Promise<void>,
  ): Promise<DriveItem[]> {
    const fileArr = Array.from(files);
    const createdAll: DriveItem[] = [];

    for (const file of fileArr) {
      const task: UploadTask = {
        id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
        filename: file.name,
        size: file.size,
        loaded: 0,
        percent: 0,
        status: 'uploading',
      };
      uploadTasks.value.unshift(task);
      const reactiveTask = uploadTasks.value[0];

      try {
        const created = await uploadDriveFileWithProgress(file, parentId, {
          onXhr: (xhr) => {
            reactiveTask.xhr = xhr;
          },
          onProgress: (loaded, total) => {
            reactiveTask.loaded = loaded;
            reactiveTask.percent = total > 0 ? Math.min(100, Math.round((loaded / total) * 100)) : 0;
          },
        });
        reactiveTask.percent = 100;
        reactiveTask.loaded = file.size;
        reactiveTask.status = 'done';
        createdAll.push(...created);
      } catch (err) {
        const msg = err instanceof Error ? err.message : '上传失败';
        reactiveTask.status = msg === '已取消上传' ? 'aborted' : 'error';
        reactiveTask.error = msg;
      } finally {
        reactiveTask.xhr = undefined;
      }
    }

    await fetchQuota();
    if (onAllDone) {
      await onAllDone();
    }
    return createdAll;
  }

  function cancelUploadTask(taskId: string) {
    const t = uploadTasks.value.find((x) => x.id === taskId);
    if (t?.xhr) {
      t.xhr.abort();
    }
  }

  function clearFinishedTasks() {
    uploadTasks.value = uploadTasks.value.filter((t) => t.status === 'uploading');
  }

  return {
    items,
    breadcrumbs,
    currentParentId,
    folderTree,
    quota,
    shares,
    loading,
    uploadTasks,
    fetchQuota,
    fetchFolderTree,
    fetchItems,
    fetchShares,
    createFolder,
    renameItem,
    moveItems,
    deleteItems,
    uploadFiles,
    cancelUploadTask,
    clearFinishedTasks,
  };
});
