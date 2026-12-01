<script setup lang="ts">
import { computed } from 'vue';
import MarkdownIt from 'markdown-it';
import taskLists from 'markdown-it-task-lists';
import hljs from 'highlight.js/lib/common';
import DOMPurify from 'dompurify';

const props = defineProps<{
  content: string;
}>();

const md: MarkdownIt = new MarkdownIt({
  html: false,
  linkify: true,
  typographer: true,
  breaks: true,
  highlight(str: string, lang: string): string {
    if (lang && hljs.getLanguage(lang)) {
      try {
        return `<pre class="hljs"><code>${hljs.highlight(str, { language: lang, ignoreIllegals: true }).value}</code></pre>`;
      } catch {
        // fallback below
      }
    }
    return `<pre class="hljs"><code>${md.utils.escapeHtml(str)}</code></pre>`;
  },
}).use(taskLists, { enabled: false, label: true });

const sanitizedHtml = computed(() => {
  const raw = md.render(props.content || '');
  return DOMPurify.sanitize(raw, {
    ADD_ATTR: ['target', 'rel'],
  });
});
</script>

<template>
  <div class="markdown-body" v-html="sanitizedHtml" />
</template>
