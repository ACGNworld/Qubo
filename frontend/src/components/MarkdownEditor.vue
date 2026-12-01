<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref, watch } from 'vue';
import { EditorState } from '@codemirror/state';
import { EditorView, keymap, placeholder as cmPlaceholder } from '@codemirror/view';
import { basicSetup } from 'codemirror';
import { markdown } from '@codemirror/lang-markdown';
import { languages } from '@codemirror/language-data';
import { defaultKeymap, indentWithTab } from '@codemirror/commands';
import { autocompletion, type CompletionContext, type Completion } from '@codemirror/autocomplete';
import { api } from '@/api/client';
import type { Attachment } from '@/types/api';

export interface WikiCandidate {
  type: 'note' | 'todo';
  title: string;
}

const props = defineProps<{
  modelValue: string;
  placeholderText?: string;
  wikiCandidates?: WikiCandidate[];
}>();

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void;
  (e: 'upload-start'): void;
  (e: 'upload-end', error?: string): void;
  (e: 'save-shortcut'): void;
}>();

const hostRef = ref<HTMLDivElement | null>(null);
let view: EditorView | null = null;
let updatingFromProp = false;

function insertTextAtCursor(text: string) {
  if (!view) return;
  const sel = view.state.selection.main;
  view.dispatch({
    changes: { from: sel.from, to: sel.to, insert: text },
    selection: { anchor: sel.from + text.length },
  });
  view.focus();
}

async function handleFilesUpload(files: FileList | File[]) {
  const list = Array.from(files);
  if (list.length === 0) return;

  emit('upload-start');
  try {
    for (const file of list) {
      const att = await api.upload<Attachment>('/attachments', file);
      const isImage = att.mime_type.startsWith('image/');
      const snippet = isImage
        ? `![${att.filename}](${att.url})\n`
        : `[${att.filename}](${att.url})\n`;
      insertTextAtCursor(snippet);
    }
    emit('upload-end');
  } catch (err) {
    const message = err instanceof Error ? err.message : '附件上传失败';
    emit('upload-end', message);
  }
}

function wikiLinkCompletion(context: CompletionContext) {
  const match = context.matchBefore(/\[\[[^\]]*$/);
  if (!match) return null;

  const candidates = props.wikiCandidates ?? [];
  if (candidates.length === 0 && !context.explicit) return null;

  const options: Completion[] = candidates
    .filter((c) => c.title.trim().length > 0)
    .map((c) => ({
      label: c.type === 'todo' ? `todo:${c.title}` : c.title,
      detail: c.type === 'todo' ? '待办' : '笔记',
      apply: (v, _completion, from, to) => {
        const insert = c.type === 'todo' ? `[[todo:${c.title}]]` : `[[${c.title}]]`;
        v.dispatch({
          changes: { from, to, insert },
          selection: { anchor: from + insert.length },
        });
      },
    }));

  return {
    from: match.from,
    options,
  };
}

defineExpose({
  uploadFiles: handleFilesUpload,
  insertSnippet: insertTextAtCursor,
});

onMounted(() => {
  if (!hostRef.value) return;

  const theme = EditorView.theme({
    '&': {
      height: '100%',
      fontSize: '14.5px',
    },
    '.cm-scroller': {
      overflow: 'auto',
      fontFamily:
        'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "PingFang SC", "Microsoft YaHei", monospace',
      lineHeight: '1.7',
      padding: '12px 16px',
    },
    '.cm-content': {
      minHeight: '300px',
    },
    '&.cm-focused': {
      outline: 'none',
    },
  });

  const domHandlers = EditorView.domEventHandlers({
    paste(event) {
      const items = event.clipboardData?.items;
      if (!items) return false;
      const files: File[] = [];
      for (const item of Array.from(items)) {
        if (item.kind === 'file') {
          const f = item.getAsFile();
          if (f) files.push(f);
        }
      }
      if (files.length > 0) {
        event.preventDefault();
        void handleFilesUpload(files);
        return true;
      }
      return false;
    },
    drop(event) {
      const files = event.dataTransfer?.files;
      if (files && files.length > 0) {
        event.preventDefault();
        void handleFilesUpload(files);
        return true;
      }
      return false;
    },
  });

  const saveKeymap = keymap.of([
    {
      key: 'Mod-s',
      run: () => {
        emit('save-shortcut');
        return true;
      },
    },
  ]);

  const state = EditorState.create({
    doc: props.modelValue ?? '',
    extensions: [
      basicSetup,
      saveKeymap,
      keymap.of([...defaultKeymap, indentWithTab]),
      markdown({ codeLanguages: languages }),
      autocompletion({ override: [wikiLinkCompletion] }),
      EditorView.lineWrapping,
      cmPlaceholder(
        props.placeholderText ?? '开始编写 Markdown 笔记，输入 [[ 引用笔记/待办，支持粘贴截图...',
      ),
      theme,
      domHandlers,
      EditorView.updateListener.of((update) => {
        if (update.docChanged && !updatingFromProp) {
          emit('update:modelValue', update.state.doc.toString());
        }
      }),
    ],
  });

  view = new EditorView({
    state,
    parent: hostRef.value,
  });
});

watch(
  () => props.modelValue,
  (nextVal) => {
    if (!view) return;
    const current = view.state.doc.toString();
    if (nextVal !== current) {
      updatingFromProp = true;
      view.dispatch({
        changes: { from: 0, to: current.length, insert: nextVal ?? '' },
      });
      updatingFromProp = false;
    }
  },
);

onBeforeUnmount(() => {
  view?.destroy();
  view = null;
});
</script>

<template>
  <div ref="hostRef" class="h-full w-full overflow-hidden bg-white dark:bg-slate-900" />
</template>
