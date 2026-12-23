<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { useAuthStore } from '@/stores/auth';
import { ApiError } from '@/api/client';

const auth = useAuthStore();
const route = useRoute();
const router = useRouter();

const mode = ref<'login' | 'register'>('login');
const username = ref('');
const password = ref('');
const loading = ref(false);
const errorMsg = ref('');

onMounted(() => {
  void auth.fetchAuthConfig();
});

async function handleSubmit() {
  errorMsg.value = '';
  loading.value = true;
  try {
    if (mode.value === 'register' && auth.allowRegister) {
      await auth.register(username.value.trim(), password.value);
    } else {
      await auth.login(username.value.trim(), password.value);
    }
    const redirect = typeof route.query.redirect === 'string' ? route.query.redirect : '/notes';
    await router.replace(redirect);
  } catch (err) {
    errorMsg.value = err instanceof ApiError ? err.message : '登录失败，请检查网络连接';
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <div class="min-h-dvh flex items-center justify-center bg-slate-50 dark:bg-slate-950 px-4 py-10">
    <div
      class="w-full max-w-sm rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-7 shadow-sm space-y-6"
    >
      <div class="text-center space-y-1.5">
        <div
          class="mx-auto flex h-11 w-11 items-center justify-center rounded-xl bg-blue-600 text-white text-lg font-bold shadow-xs"
        >
          Q
        </div>
        <h1 class="text-xl font-semibold text-slate-900 dark:text-slate-100">
          {{ mode === 'register' ? '注册账号' : '登录 Qubo' }}
        </h1>
        <p class="text-xs text-slate-500 dark:text-slate-400">轻量自托管多端笔记、待办与文件云盘</p>
      </div>

      <div
        v-if="errorMsg"
        class="rounded-lg border border-rose-200 dark:border-rose-900 bg-rose-50 dark:bg-rose-950/60 px-3 py-2 text-xs text-rose-700 dark:text-rose-300"
      >
        {{ errorMsg }}
      </div>

      <form @submit.prevent="handleSubmit" class="space-y-4">
        <div>
          <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">用户名</label>
          <input
            v-model="username"
            type="text"
            autocomplete="username"
            required
            placeholder="请输入用户名"
            class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-blue-500 focus:outline-none"
          />
        </div>

        <div>
          <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">密码</label>
          <input
            v-model="password"
            type="password"
            autocomplete="current-password"
            required
            placeholder="请输入密码"
            class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-blue-500 focus:outline-none"
          />
        </div>

        <button
          type="submit"
          :disabled="loading"
          class="w-full rounded-lg bg-blue-600 py-2.5 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-60 transition-colors cursor-pointer"
        >
          {{ loading ? '提交中...' : mode === 'register' ? '注册并登录' : '登录' }}
        </button>
      </form>

      <div v-if="auth.allowRegister" class="text-center text-xs text-slate-500">
        <button
          type="button"
          @click="
            mode = mode === 'login' ? 'register' : 'login';
            errorMsg = '';
          "
          class="text-blue-600 hover:underline cursor-pointer"
        >
          {{ mode === 'login' ? '没有账号？注册新用户' : '已有账号？返回登录' }}
        </button>
      </div>
    </div>
  </div>
</template>
