<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import {
  FileText,
  CheckSquare,
  HardDrive,
  Trash2,
  Settings,
  LogOut,
  Search,
  Sun,
  Moon,
  Monitor,
} from 'lucide-vue-next';
import SearchModal from '@/components/SearchModal.vue';
import { useAuthStore } from '@/stores/auth';
import { useSettingsStore } from '@/stores/settings';

const route = useRoute();
const router = useRouter();
const auth = useAuthStore();
const settingsStore = useSettingsStore();

const searchOpen = ref(false);

const navItems = [
  { to: '/notes', label: '笔记', icon: FileText },
  { to: '/todos', label: '待办', icon: CheckSquare },
  { to: '/drive', label: '云盘', icon: HardDrive },
  { to: '/trash', label: '回收站', icon: Trash2 },
  { to: '/settings', label: '设置', icon: Settings },
];

const mobileNavItems = [
  { to: '/notes', label: '笔记', icon: FileText },
  { to: '/todos', label: '待办', icon: CheckSquare },
  { to: '/drive', label: '云盘', icon: HardDrive },
  { to: '/settings', label: '设置', icon: Settings },
];

function handleGlobalKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    searchOpen.value = !searchOpen.value;
  } else if (e.key === 'Escape' && searchOpen.value) {
    searchOpen.value = false;
  }
}

onMounted(async () => {
  window.addEventListener('keydown', handleGlobalKeydown);
  if (auth.isLoggedIn) {
    if (!settingsStore.loaded) {
      try {
        await settingsStore.fetchSettings();
      } catch {
        // ignore
      }
    }
    settingsStore.startReminderPolling();
  }
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleGlobalKeydown);
});

async function handleLogout() {
  settingsStore.stopReminderPolling();
  await auth.logout();
  await router.push('/login');
}
</script>

<template>
  <div class="flex h-dvh w-full overflow-hidden bg-slate-50 dark:bg-slate-950 text-slate-900 dark:text-slate-100">
    <!-- Desktop Sidebar Rail -->
    <aside
      class="hidden md:flex md:w-16 lg:w-52 shrink-0 flex-col justify-between border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 py-4 px-2 lg:px-3"
    >
      <div class="space-y-4">
        <div class="flex items-center justify-between px-2 py-1">
          <div class="flex items-center gap-2.5">
            <div
              class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-blue-600 text-white font-bold shadow-xs"
            >
              M
            </div>
            <span class="hidden lg:inline font-semibold tracking-tight text-slate-900 dark:text-slate-100">
              MyTodo
            </span>
          </div>
        </div>

        <!-- Global Search Trigger -->
        <button
          type="button"
          @click="searchOpen = true"
          class="flex w-full items-center justify-center lg:justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/70 px-2.5 py-1.5 text-xs text-slate-500 dark:text-slate-400 hover:border-blue-400 cursor-pointer"
          title="全局搜索 (Ctrl+K)"
        >
          <span class="flex items-center gap-2">
            <Search class="h-3.5 w-3.5 shrink-0" />
            <span class="hidden lg:inline">全局搜索</span>
          </span>
          <kbd class="hidden lg:inline rounded bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 px-1 py-0.5 text-[10px]">
            Ctrl+K
          </kbd>
        </button>

        <nav class="space-y-1">
          <router-link
            v-for="item in navItems"
            :key="item.to"
            :to="item.to"
            class="flex items-center justify-center lg:justify-start gap-3 rounded-lg px-2.5 py-2 text-sm font-medium transition-colors"
            :class="
              route.path.startsWith(item.to)
                ? 'bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-400'
                : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100'
            "
          >
            <component :is="item.icon" class="h-4.5 w-4.5 shrink-0" />
            <span class="hidden lg:inline">{{ item.label }}</span>
          </router-link>
        </nav>
      </div>

      <div class="space-y-1.5 border-t border-slate-100 dark:border-slate-800 pt-3">
        <button
          type="button"
          @click="settingsStore.cycleTheme()"
          class="flex w-full items-center justify-center lg:justify-start gap-3 rounded-lg px-2.5 py-2 text-sm text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
          title="切换外观主题"
        >
          <Sun v-if="settingsStore.settings.theme === 'light'" class="h-4.5 w-4.5 shrink-0" />
          <Moon v-else-if="settingsStore.settings.theme === 'dark'" class="h-4.5 w-4.5 shrink-0" />
          <Monitor v-else class="h-4.5 w-4.5 shrink-0" />
          <span class="hidden lg:inline">
            主题：{{
              settingsStore.settings.theme === 'dark'
                ? '暗色'
                : settingsStore.settings.theme === 'light'
                  ? '浅色'
                  : '跟随系统'
            }}
          </span>
        </button>

        <div class="hidden lg:flex items-center gap-2 px-2.5 py-1 text-xs text-slate-500 dark:text-slate-400 truncate">
          <span class="h-2 w-2 rounded-full bg-emerald-500 shrink-0" />
          <span class="truncate font-medium text-slate-700 dark:text-slate-200">{{ auth.user?.username }}</span>
          <span
            v-if="auth.isAdmin"
            class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-300"
          >
            管理员
          </span>
        </div>

        <button
          type="button"
          @click="handleLogout"
          class="flex w-full items-center justify-center lg:justify-start gap-3 rounded-lg px-2.5 py-2 text-sm text-slate-600 dark:text-slate-300 hover:bg-rose-50 dark:hover:bg-rose-950/50 hover:text-rose-600 transition-colors cursor-pointer"
          title="退出登录"
        >
          <LogOut class="h-4.5 w-4.5 shrink-0" />
          <span class="hidden lg:inline">退出登录</span>
        </button>
      </div>
    </aside>

    <!-- Main Content Area -->
    <main class="flex-1 min-w-0 h-full overflow-hidden pb-14 md:pb-0">
      <slot />
    </main>

    <!-- Mobile Bottom Navigation -->
    <nav
      class="md:hidden fixed bottom-0 inset-x-0 z-30 flex h-14 items-center justify-around border-t border-slate-200 dark:border-slate-800 bg-white/95 dark:bg-slate-900/95 backdrop-blur-xs"
    >
      <router-link
        v-for="item in mobileNavItems"
        :key="item.to"
        :to="item.to"
        class="flex flex-1 flex-col items-center justify-center gap-0.5 py-1 text-[11px] font-medium transition-colors"
        :class="
          route.path.startsWith(item.to)
            ? 'text-blue-600 dark:text-blue-400'
            : 'text-slate-500 dark:text-slate-400'
        "
      >
        <component :is="item.icon" class="h-5 w-5" />
        <span>{{ item.label }}</span>
      </router-link>
      <button
        type="button"
        @click="searchOpen = true"
        class="flex flex-1 flex-col items-center justify-center gap-0.5 py-1 text-[11px] font-medium text-slate-500 dark:text-slate-400"
      >
        <Search class="h-5 w-5" />
        <span>搜索</span>
      </button>
    </nav>

    <SearchModal :open="searchOpen" @close="searchOpen = false" />
  </div>
</template>
