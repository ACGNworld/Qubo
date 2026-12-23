import { getStoredToken } from '@/api/client';
import type { DriveItem } from '@/types/api';

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(val >= 10 ? 1 : 2)} ${units[idx]}`;
}

export function getExtension(filename: string): string {
  const idx = filename.lastIndexOf('.');
  if (idx <= 0 || idx === filename.length - 1) return '';
  return filename.slice(idx + 1).toLowerCase();
}

export function isPreviewableImage(mime: string, name: string): boolean {
  const m = mime.toLowerCase();
  if (['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif'].includes(m)) {
    return true;
  }
  return ['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif'].includes(getExtension(name));
}

export function isPreviewablePdf(mime: string, name: string): boolean {
  return mime.toLowerCase() === 'application/pdf' || getExtension(name) === 'pdf';
}

export function isPreviewableVideo(mime: string, name: string): boolean {
  const m = mime.toLowerCase();
  return m.startsWith('video/') || ['mp4', 'webm', 'ogv', 'mov', 'mkv'].includes(getExtension(name));
}

export function isPreviewableAudio(mime: string, name: string): boolean {
  const m = mime.toLowerCase();
  return m.startsWith('audio/') || ['mp3', 'wav', 'ogg', 'flac', 'm4a', 'aac'].includes(getExtension(name));
}

const TEXT_EXTENSIONS = new Set([
  'txt',
  'md',
  'markdown',
  'json',
  'yaml',
  'yml',
  'toml',
  'xml',
  'csv',
  'log',
  'ini',
  'conf',
  'env',
  'sh',
  'bash',
  'zsh',
  'py',
  'rs',
  'ts',
  'tsx',
  'js',
  'jsx',
  'mjs',
  'cjs',
  'vue',
  'css',
  'scss',
  'less',
  'html',
  'htm',
  'svg',
  'sql',
  'go',
  'java',
  'c',
  'cc',
  'cpp',
  'h',
  'hpp',
  'rb',
  'php',
  'dockerfile',
  'makefile',
  'gitignore',
]);

export function isPreviewableText(mime: string, name: string): boolean {
  const m = mime.toLowerCase();
  if (
    m.startsWith('text/') ||
    m === 'application/json' ||
    m === 'application/xml' ||
    m === 'application/javascript' ||
    m === 'application/x-yaml' ||
    m === 'image/svg+xml'
  ) {
    return true;
  }
  const lower = name.toLowerCase();
  if (lower === 'dockerfile' || lower === 'makefile' || lower === 'readme' || lower === 'license') {
    return true;
  }
  return TEXT_EXTENSIONS.has(getExtension(name));
}

export function isMarkdownFile(name: string): boolean {
  const ext = getExtension(name);
  return ext === 'md' || ext === 'markdown';
}

export function driveFileContentUrl(
  fileId: string,
  options?: { disposition?: 'inline' | 'attachment'; preview?: 'text' },
): string {
  const params = new URLSearchParams();
  if (options?.disposition) params.set('disposition', options.disposition);
  if (options?.preview) params.set('preview', options.preview);
  const qs = params.toString();
  return `/api/v1/drive/files/${encodeURIComponent(fileId)}/content${qs ? `?${qs}` : ''}`;
}

export function publicDriveFileContentUrl(
  shareToken: string,
  fileId: string,
  options?: { disposition?: 'inline' | 'attachment'; preview?: 'text'; accessToken?: string },
): string {
  const params = new URLSearchParams();
  if (options?.disposition) params.set('disposition', options.disposition);
  if (options?.preview) params.set('preview', options.preview);
  if (options?.accessToken) params.set('access_token', options.accessToken);
  const qs = params.toString();
  return `/api/v1/public/drive-shares/${encodeURIComponent(shareToken)}/files/${encodeURIComponent(fileId)}/content${qs ? `?${qs}` : ''}`;
}

export interface UploadProgressCallbacks {
  onProgress?: (loaded: number, total: number) => void;
  onXhr?: (xhr: XMLHttpRequest) => void;
}

export function uploadDriveFileWithProgress(
  file: File,
  parentId: string | null,
  callbacks?: UploadProgressCallbacks,
): Promise<DriveItem[]> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    callbacks?.onXhr?.(xhr);

    const params = new URLSearchParams();
    if (parentId) params.set('parent_id', parentId);
    params.set('conflict_policy', 'rename');

    xhr.open('POST', `/api/v1/drive/files?${params.toString()}`, true);
    xhr.withCredentials = true;
    const token = getStoredToken();
    if (token) {
      xhr.setRequestHeader('Authorization', `Bearer ${token}`);
    }

    xhr.upload.onprogress = (ev) => {
      if (ev.lengthComputable) {
        callbacks?.onProgress?.(ev.loaded, ev.total);
      }
    };

    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          resolve(JSON.parse(xhr.responseText) as DriveItem[]);
        } catch {
          reject(new Error('解析上传响应失败'));
        }
      } else {
        let msg = `上传失败 (${xhr.status})`;
        try {
          const parsed = JSON.parse(xhr.responseText);
          if (parsed?.error?.message) msg = parsed.error.message;
        } catch {
          // ignore
        }
        reject(new Error(msg));
      }
    };

    xhr.onerror = () => reject(new Error('网络错误，上传中断'));
    xhr.onabort = () => reject(new Error('已取消上传'));

    const formData = new FormData();
    if (parentId) formData.append('parent_id', parentId);
    formData.append('conflict_policy', 'rename');
    formData.append('file', file);
    xhr.send(formData);
  });
}

export async function downloadBlobPost(path: string, body: unknown, fallbackFilename: string) {
  const headers: HeadersInit = {
    'Content-Type': 'application/json',
  };
  const token = getStoredToken();
  if (token) headers.Authorization = `Bearer ${token}`;

  const resp = await fetch(`/api/v1${path}`, {
    method: 'POST',
    headers,
    body: JSON.stringify(body),
    credentials: 'include',
  });
  if (!resp.ok) {
    let msg = `下载失败 (${resp.status})`;
    try {
      const data = await resp.json();
      if (data?.error?.message) msg = data.error.message;
    } catch {
      // ignore
    }
    throw new Error(msg);
  }
  const blob = await resp.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = fallbackFilename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}
