<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue';
import { useRouter } from 'vue-router';
import {
  Shield,
  KeyRound,
  UserPlus,
  LogOut,
  Bell,
  Download,
  Sparkles,
  Palette,
  Send,
  Trash2,
  HardDrive,
} from 'lucide-vue-next';
import AppShell from '@/components/AppShell.vue';
import { api, ApiError, getStoredToken } from '@/api/client';
import { useAuthStore } from '@/stores/auth';
import { useSettingsStore } from '@/stores/settings';
import { formatBytes } from '@/utils/drive';
import type {
  Attachment,
  OrphanCleanupResult,
  SystemSettings,
  ThemeMode,
  UserInfo,
} from '@/types/api';

const auth = useAuthStore();
const settingsStore = useSettingsStore();
const router = useRouter();

const oldPassword = ref('');
const newPassword = ref('');
const pwdMessage = ref('');
const pwdError = ref('');
const sessionMsg = ref('');

// User Preferences & Reminders
const prefForm = reactive({
  theme: 'system' as ThemeMode,
  default_remind_minutes_before: 15,
  web_notification_enabled: false,
  bark_url: '',
  webhook_url: '',
  smtp: {
    enabled: false,
    host: '',
    port: 587,
    username: '',
    password: '',
    from_email: '',
    to_email: '',
  },
});
const prefMsg = ref('');
const prefErr = ref('');

// Export & Orphans
const orphans = ref<Attachment[] | null>(null);
const storageMsg = ref('');

// Admin state
const users = ref<UserInfo[]>([]);
const allowRegister = ref(false);
const defaultQuotaMb = ref(5120);
const newUsername = ref('');
const newUserPassword = ref('');
const newUserRole = ref<'user' | 'admin'>('user');
const adminMsg = ref('');
const adminError = ref('');

async function loadAllSettings() {
  await settingsStore.fetchSettings();
  const s = settingsStore.settings;
  prefForm.theme = s.theme;
  prefForm.default_remind_minutes_before = s.default_remind_minutes_before;
  prefForm.web_notification_enabled = s.web_notification_enabled;
  prefForm.bark_url = s.bark_url;
  prefForm.webhook_url = s.webhook_url;
  prefForm.smtp = { ...s.smtp };

  if (auth.isAdmin) {
    try {
      const [u, sys] = await Promise.all([
        api.get<UserInfo[]>('/admin/users'),
        api.get<SystemSettings>('/admin/settings'),
      ]);
      users.value = u;
      allowRegister.value = sys.allow_register;
      defaultQuotaMb.value = Math.round((sys.default_drive_quota_bytes ?? 0) / (1024 * 1024));
    } catch {
      // ignore
    }
  }
}

onMounted(() => {
  void loadAllSettings();
});

async function savePreferences() {
  prefMsg.value = '';
  prefErr.value = '';
  try {
    if (
      prefForm.web_notification_enabled &&
      typeof Notification !== 'undefined' &&
      Notification.permission === 'default'
    ) {
      await Notification.requestPermission();
    }
    await settingsStore.updateSettings({
      theme: prefForm.theme,
      default_remind_minutes_before: Number(prefForm.default_remind_minutes_before),
      web_notification_enabled: prefForm.web_notification_enabled,
      bark_url: prefForm.bark_url,
      webhook_url: prefForm.webhook_url,
      smtp: { ...prefForm.smtp },
    });
    prefMsg.value = '偏好与提醒设置已保存';
  } catch (err) {
    prefErr.value = err instanceof ApiError ? err.message : '保存设置失败';
  }
}

async function testChannel(channel: 'bark' | 'webhook' | 'smtp') {
  prefMsg.value = '';
  prefErr.value = '';
  try {
    await savePreferences();
    await api.post('/settings/test-notification', { channel });
    prefMsg.value = `测试通知已通过 ${channel.toUpperCase()} 发送`;
  } catch (err) {
    prefErr.value = err instanceof ApiError ? err.message : '发送测试通知失败';
  }
}

async function downloadExportZip() {
  storageMsg.value = '';
  const headers: HeadersInit = {};
  const token = getStoredToken();
  if (token) headers.Authorization = `Bearer ${token}`;

  const resp = await fetch('/api/v1/export', { headers, credentials: 'include' });
  if (!resp.ok) {
    storageMsg.value = '导出失败';
    return;
  }
  const blob = await resp.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `mytodo-export-${new Date().toISOString().slice(0, 10)}.zip`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
  storageMsg.value = '已导出 ZIP 备份包';
}

async function scanOrphans() {
  storageMsg.value = '';
  orphans.value = await api.get<Attachment[]>('/attachments/orphans');
}

async function cleanupOrphans() {
  const res = await api.post<OrphanCleanupResult>('/attachments/orphans/cleanup');
  orphans.value = [];
  storageMsg.value = `已清理 ${res.deleted_count} 个孤立附件，释放 ${(res.freed_bytes / 1024).toFixed(1)} KB`;
}

async function handleChangePassword() {
  pwdMessage.value = '';
  pwdError.value = '';
  try {
    await auth.changePassword(oldPassword.value, newPassword.value);
    oldPassword.value = '';
    newPassword.value = '';
    pwdMessage.value = '密码已更新';
  } catch (err) {
    pwdError.value = err instanceof ApiError ? err.message : '修改密码失败';
  }
}

async function handleLogoutOthers() {
  sessionMsg.value = '';
  await auth.logoutOthers();
  sessionMsg.value = '已注销所有其他设备的登录状态';
}

async function handleLogout() {
  settingsStore.stopReminderPolling();
  await auth.logout();
  await router.replace('/login');
}

async function toggleAllowRegister() {
  adminMsg.value = '';
  adminError.value = '';
  try {
    const updated = await api.patch<SystemSettings>('/admin/settings', {
      allow_register: !allowRegister.value,
      default_drive_quota_bytes: Math.max(0, Math.round(defaultQuotaMb.value)) * 1024 * 1024,
    });
    allowRegister.value = updated.allow_register;
    adminMsg.value = updated.allow_register ? '已开启公开注册' : '已关闭公开注册';
  } catch (err) {
    adminError.value = err instanceof ApiError ? err.message : '更新设置失败';
  }
}

async function saveDefaultQuota() {
  adminMsg.value = '';
  adminError.value = '';
  try {
    const bytes = Math.max(0, Math.round(Number(defaultQuotaMb.value) || 0)) * 1024 * 1024;
    const updated = await api.patch<SystemSettings>('/admin/settings', {
      allow_register: allowRegister.value,
      default_drive_quota_bytes: bytes,
    });
    defaultQuotaMb.value = Math.round(updated.default_drive_quota_bytes / (1024 * 1024));
    adminMsg.value =
      bytes === 0
        ? '已将默认云盘配额设为不限制'
        : `已将默认云盘配额更新为 ${formatBytes(updated.default_drive_quota_bytes)}`;
  } catch (err) {
    adminError.value = err instanceof ApiError ? err.message : '更新默认配额失败';
  }
}

async function editUserQuota(u: UserInfo) {
  const currentHint =
    u.storage_quota_bytes == null
      ? ''
      : String(Math.round(u.storage_quota_bytes / (1024 * 1024)));
  const input = window.prompt(
    `设置用户「${u.username}」的云盘配额（单位 MB）：\n• 留空 = 继承系统默认配额\n• 输入 0 = 不限制空间\n• 输入正整数 = 自定义上限（如 10240 = 10 GB）`,
    currentHint,
  );
  if (input === null) return;
  adminMsg.value = '';
  adminError.value = '';
  try {
    const trimmed = input.trim();
    const quotaBytes =
      trimmed === ''
        ? null
        : Math.max(0, Math.round(Number(trimmed))) * 1024 * 1024;
    if (trimmed !== '' && !Number.isFinite(Number(trimmed))) {
      adminError.value = '请输入合法的数字（单位 MB）';
      return;
    }
    const updated = await api.patch<UserInfo>(`/admin/users/${u.id}`, {
      storage_quota_bytes: quotaBytes,
    });
    const idx = users.value.findIndex((item) => item.id === u.id);
    if (idx !== -1) users.value[idx] = updated;
    adminMsg.value = `已更新 ${u.username} 的云盘配额`;
  } catch (err) {
    adminError.value = err instanceof ApiError ? err.message : '更新配额失败';
  }
}

async function handleCreateUser() {
  adminMsg.value = '';
  adminError.value = '';
  try {
    const created = await api.post<UserInfo>('/admin/users', {
      username: newUsername.value.trim(),
      password: newUserPassword.value,
      role: newUserRole.value,
    });
    users.value.push(created);
    newUsername.value = '';
    newUserPassword.value = '';
    adminMsg.value = `已创建用户 ${created.username}`;
  } catch (err) {
    adminError.value = err instanceof ApiError ? err.message : '创建用户失败';
  }
}

async function toggleUserActive(u: UserInfo) {
  adminMsg.value = '';
  adminError.value = '';
  try {
    const updated = await api.patch<UserInfo>(`/admin/users/${u.id}`, {
      is_active: !u.is_active,
    });
    const idx = users.value.findIndex((item) => item.id === u.id);
    if (idx !== -1) users.value[idx] = updated;
  } catch (err) {
    adminError.value = err instanceof ApiError ? err.message : '操作失败';
  }
}

async function resetUserPassword(u: UserInfo) {
  const pwd = window.prompt(`为用户「${u.username}」设置新密码（至少 6 位）：`);
  if (!pwd) return;
  adminMsg.value = '';
  adminError.value = '';
  try {
    await api.patch(`/admin/users/${u.id}`, { password: pwd });
    adminMsg.value = `已重置 ${u.username} 的密码`;
  } catch (err) {
    adminError.value = err instanceof ApiError ? err.message : '重置密码失败';
  }
}
</script>

<template>
  <AppShell>
    <div class="h-full overflow-y-auto bg-slate-50/50 dark:bg-slate-950 p-4 sm:p-8">
      <div class="mx-auto max-w-2xl space-y-6">
        <div>
          <h1 class="text-xl font-semibold">账号与系统设置</h1>
          <p class="text-xs text-slate-500 dark:text-slate-400 mt-1">
            当前登录：<span class="font-medium text-slate-700 dark:text-slate-200">{{ auth.user?.username }}</span>
            （{{ auth.isAdmin ? '管理员' : '普通用户' }}）
          </p>
        </div>

        <!-- Theme & Shortcuts -->
        <section class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
          <div class="flex items-center gap-2 text-sm font-semibold">
            <Palette class="h-4 w-4 text-blue-600" />
            <span>外观与快捷键</span>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-3">
            <span class="text-xs text-slate-600 dark:text-slate-300">界面主题</span>
            <div class="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 p-0.5 text-xs">
              <button
                v-for="opt in [
                  { id: 'system', label: '跟随系统' },
                  { id: 'light', label: '浅色' },
                  { id: 'dark', label: '暗色' },
                ]"
                :key="opt.id"
                type="button"
                @click="
                  prefForm.theme = opt.id as ThemeMode;
                  savePreferences();
                "
                class="rounded-md px-3 py-1 cursor-pointer"
                :class="
                  prefForm.theme === opt.id
                    ? 'bg-blue-600 text-white'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
                "
              >
                {{ opt.label }}
              </button>
            </div>
          </div>

          <div class="grid sm:grid-cols-3 gap-2 pt-2 border-t border-slate-100 dark:border-slate-800 text-xs text-slate-500 dark:text-slate-400">
            <div><kbd class="rounded border px-1.5 py-0.5">Ctrl+K</kbd> 全局搜索</div>
            <div><kbd class="rounded border px-1.5 py-0.5">Ctrl+S</kbd> 立即保存笔记</div>
            <div><kbd class="rounded border px-1.5 py-0.5">[[</kbd> 引用笔记/待办</div>
          </div>
        </section>

        <!-- Reminders & Notification Channels -->
        <section class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
          <div class="flex items-center gap-2 text-sm font-semibold">
            <Bell class="h-4 w-4 text-blue-600" />
            <span>到期提醒与通知通道</span>
          </div>

          <div v-if="prefMsg" class="rounded-lg bg-emerald-50 dark:bg-emerald-950 px-3 py-2 text-xs text-emerald-700 dark:text-emerald-300">
            {{ prefMsg }}
          </div>
          <div v-if="prefErr" class="rounded-lg bg-rose-50 dark:bg-rose-950 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
            {{ prefErr }}
          </div>

          <div class="grid sm:grid-cols-2 gap-3 text-xs">
            <div>
              <label class="block text-slate-600 dark:text-slate-300 mb-1">默认提前提醒（分钟）</label>
              <input
                v-model.number="prefForm.default_remind_minutes_before"
                type="number"
                min="0"
                max="10080"
                class="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm"
              />
            </div>
            <div class="flex items-end pb-1.5">
              <label class="inline-flex items-center gap-2 cursor-pointer text-sm">
                <input v-model="prefForm.web_notification_enabled" type="checkbox" class="accent-blue-600" />
                <span>启用浏览器系统通知</span>
              </label>
            </div>
          </div>

          <div class="space-y-2.5 text-xs">
            <div class="flex gap-2">
              <input
                v-model="prefForm.bark_url"
                type="url"
                placeholder="Bark 推送 URL（例如 https://api.day.app/你的Key）"
                class="flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm"
              />
              <button
                type="button"
                @click="testChannel('bark')"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-3 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer shrink-0"
              >
                <Send class="h-3.5 w-3.5" />
                测试
              </button>
            </div>

            <div class="flex gap-2">
              <input
                v-model="prefForm.webhook_url"
                type="url"
                placeholder="通用 Webhook URL（飞书 / 钉钉 / 企业微信 / ntfy）"
                class="flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm"
              />
              <button
                type="button"
                @click="testChannel('webhook')"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-3 py-1.5 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer shrink-0"
              >
                <Send class="h-3.5 w-3.5" />
                测试
              </button>
            </div>
          </div>

          <div class="border-t border-slate-100 dark:border-slate-800 pt-3 space-y-2.5 text-xs">
            <div class="flex items-center justify-between">
              <label class="inline-flex items-center gap-2 cursor-pointer font-medium">
                <input v-model="prefForm.smtp.enabled" type="checkbox" class="accent-blue-600" />
                <span>启用 SMTP 邮件提醒</span>
              </label>
              <button
                v-if="prefForm.smtp.enabled"
                type="button"
                @click="testChannel('smtp')"
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
              >
                <Send class="h-3 w-3" />
                测试邮件
              </button>
            </div>

            <div v-if="prefForm.smtp.enabled" class="grid sm:grid-cols-2 gap-2.5">
              <input
                v-model="prefForm.smtp.host"
                type="text"
                placeholder="SMTP 服务器（如 smtp.qq.com）"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm"
              />
              <input
                v-model.number="prefForm.smtp.port"
                type="number"
                placeholder="端口（默认 587）"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm"
              />
              <input
                v-model="prefForm.smtp.username"
                type="text"
                placeholder="SMTP 用户名"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm"
              />
              <input
                v-model="prefForm.smtp.password"
                type="password"
                placeholder="SMTP 授权码 / 密码"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm"
              />
              <input
                v-model="prefForm.smtp.from_email"
                type="email"
                placeholder="发件人邮箱"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm"
              />
              <input
                v-model="prefForm.smtp.to_email"
                type="email"
                placeholder="收件人邮箱"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm"
              />
            </div>
          </div>

          <div class="flex justify-end">
            <button
              type="button"
              @click="savePreferences"
              class="rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 cursor-pointer"
            >
              保存提醒设置
            </button>
          </div>
        </section>

        <!-- Data Export & Orphan Cleanup -->
        <section class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-3">
          <div class="flex items-center gap-2 text-sm font-semibold">
            <Download class="h-4 w-4 text-blue-600" />
            <span>数据导出与附件维护</span>
          </div>

          <p v-if="storageMsg" class="rounded-lg bg-emerald-50 dark:bg-emerald-950 px-3 py-2 text-xs text-emerald-700 dark:text-emerald-300">
            {{ storageMsg }}
          </p>

          <div class="flex flex-wrap gap-3">
            <button
              type="button"
              @click="downloadExportZip"
              class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 dark:bg-slate-700 px-3.5 py-2 text-sm text-white hover:bg-slate-800 cursor-pointer"
            >
              <Download class="h-4 w-4" />
              导出全部数据（ZIP）
            </button>

            <button
              type="button"
              @click="scanOrphans"
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 px-3.5 py-2 text-sm hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
            >
              <Sparkles class="h-4 w-4" />
              扫描孤立附件
            </button>

            <router-link
              to="/trash"
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 px-3.5 py-2 text-sm hover:bg-slate-50 dark:hover:bg-slate-800"
            >
              <Trash2 class="h-4 w-4" />
              打开回收站
            </router-link>
          </div>

          <div
            v-if="orphans !== null"
            class="rounded-xl border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/60 p-3 text-xs space-y-2"
          >
            <div class="flex items-center justify-between">
              <span>发现 {{ orphans.length }} 个未被任何笔记引用的孤立附件</span>
              <button
                v-if="orphans.length > 0"
                type="button"
                @click="cleanupOrphans"
                class="rounded bg-rose-600 px-2.5 py-1 text-white hover:bg-rose-700 cursor-pointer"
              >
                一键清理
              </button>
            </div>
          </div>
        </section>

        <!-- Change Password -->
        <section class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
          <div class="flex items-center gap-2 text-sm font-semibold">
            <KeyRound class="h-4 w-4 text-blue-600" />
            <span>修改密码</span>
          </div>

          <div v-if="pwdMessage" class="rounded-lg bg-emerald-50 dark:bg-emerald-950 px-3 py-2 text-xs text-emerald-700 dark:text-emerald-300">
            {{ pwdMessage }}
          </div>
          <div v-if="pwdError" class="rounded-lg bg-rose-50 dark:bg-rose-950 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
            {{ pwdError }}
          </div>

          <form @submit.prevent="handleChangePassword" class="grid sm:grid-cols-2 gap-3">
            <input
              v-model="oldPassword"
              type="password"
              required
              placeholder="当前密码"
              class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm focus:outline-none"
            />
            <input
              v-model="newPassword"
              type="password"
              required
              minlength="6"
              placeholder="新密码（至少 6 位）"
              class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-2 text-sm focus:outline-none"
            />
            <div class="sm:col-span-2 flex justify-end">
              <button
                type="submit"
                class="rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 cursor-pointer"
              >
                更新密码
              </button>
            </div>
          </form>
        </section>

        <!-- Sessions -->
        <section class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-3">
          <h2 class="text-sm font-semibold">设备会话管理</h2>
          <p v-if="sessionMsg" class="rounded-lg bg-emerald-50 dark:bg-emerald-950 px-3 py-2 text-xs text-emerald-700 dark:text-emerald-300">
            {{ sessionMsg }}
          </p>
          <div class="flex flex-wrap gap-3">
            <button
              type="button"
              @click="handleLogoutOthers"
              class="rounded-lg border border-slate-200 dark:border-slate-700 px-3.5 py-2 text-sm hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
            >
              注销所有其他设备
            </button>
            <button
              type="button"
              @click="handleLogout"
              class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 dark:border-rose-900 bg-rose-50 dark:bg-rose-950/60 px-3.5 py-2 text-sm text-rose-700 dark:text-rose-400 hover:bg-rose-100 cursor-pointer"
            >
              <LogOut class="h-4 w-4" />
              退出当前账号
            </button>
          </div>
        </section>

        <!-- Admin Panel -->
        <section
          v-if="auth.isAdmin"
          class="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-5"
        >
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2 text-sm font-semibold">
              <Shield class="h-4 w-4 text-blue-600" />
              <span>管理员控制台</span>
            </div>

            <button
              type="button"
              @click="toggleAllowRegister"
              class="rounded-lg border px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors"
              :class="
                allowRegister
                  ? 'border-emerald-200 dark:border-emerald-900 bg-emerald-50 dark:bg-emerald-950 text-emerald-700 dark:text-emerald-300'
                  : 'border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 text-slate-600 dark:text-slate-300'
              "
            >
              公开注册：{{ allowRegister ? '已开启' : '已关闭（推荐）' }}
            </button>
          </div>

          <div v-if="adminMsg" class="rounded-lg bg-emerald-50 dark:bg-emerald-950 px-3 py-2 text-xs text-emerald-700 dark:text-emerald-300">
            {{ adminMsg }}
          </div>
          <div v-if="adminError" class="rounded-lg bg-rose-50 dark:bg-rose-950 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
            {{ adminError }}
          </div>

          <!-- Global Default Drive Quota -->
          <div class="flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 dark:border-slate-800 pt-4 text-xs">
            <div class="flex items-center gap-1.5 font-medium text-slate-600 dark:text-slate-300">
              <HardDrive class="h-3.5 w-3.5 text-blue-600" />
              <span>默认单用户云盘配额（MB，0 = 不限制）</span>
            </div>
            <div class="flex items-center gap-2">
              <input
                v-model.number="defaultQuotaMb"
                type="number"
                min="0"
                step="256"
                class="w-28 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1 text-sm focus:outline-none"
              />
              <button
                type="button"
                @click="saveDefaultQuota"
                class="rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 cursor-pointer"
              >
                保存配额
              </button>
            </div>
          </div>

          <form @submit.prevent="handleCreateUser" class="space-y-2.5 border-t border-slate-100 dark:border-slate-800 pt-4">
            <div class="flex items-center gap-1.5 text-xs font-medium text-slate-600 dark:text-slate-300">
              <UserPlus class="h-3.5 w-3.5" />
              <span>创建新用户</span>
            </div>
            <div class="grid sm:grid-cols-4 gap-2">
              <input
                v-model="newUsername"
                type="text"
                required
                placeholder="用户名"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm focus:outline-none"
              />
              <input
                v-model="newUserPassword"
                type="password"
                required
                minlength="6"
                placeholder="初始密码"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm focus:outline-none"
              />
              <select
                v-model="newUserRole"
                class="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-sm focus:outline-none"
              >
                <option value="user">普通用户</option>
                <option value="admin">管理员</option>
              </select>
              <button
                type="submit"
                class="rounded-lg bg-blue-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-blue-700 cursor-pointer"
              >
                创建
              </button>
            </div>
          </form>

          <div class="border-t border-slate-100 dark:border-slate-800 pt-4 space-y-2">
            <div class="text-xs font-medium text-slate-600 dark:text-slate-300">用户列表（{{ users.length }}）</div>
            <div class="divide-y divide-slate-100 dark:divide-slate-800 rounded-xl border border-slate-200 dark:border-slate-700">
              <div
                v-for="u in users"
                :key="u.id"
                class="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-sm"
              >
                <div class="flex items-center gap-2">
                  <span class="font-medium">{{ u.username }}</span>
                  <span class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-600 dark:text-slate-300">
                    {{ u.role }}
                  </span>
                  <span
                    class="rounded px-1.5 py-0.5 text-[11px]"
                    :class="
                      u.is_active
                        ? 'bg-emerald-50 dark:bg-emerald-950 text-emerald-700 dark:text-emerald-300'
                        : 'bg-rose-50 dark:bg-rose-950 text-rose-700 dark:text-rose-300'
                    "
                  >
                    {{ u.is_active ? '正常' : '已禁用' }}
                  </span>
                  <span class="text-[11px] text-slate-400">
                    云盘：{{ formatBytes(u.storage_used_bytes ?? 0) }} /
                    {{
                      u.storage_quota_bytes == null
                        ? `默认(${defaultQuotaMb === 0 ? '不限' : formatBytes(defaultQuotaMb * 1024 * 1024)})`
                        : u.storage_quota_bytes === 0
                          ? '不限'
                          : formatBytes(u.storage_quota_bytes)
                    }}
                  </span>
                </div>

                <div class="flex items-center gap-2 text-xs">
                  <button
                    type="button"
                    @click="editUserQuota(u)"
                    class="rounded border border-slate-200 dark:border-slate-700 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
                  >
                    配额
                  </button>
                  <button
                    type="button"
                    @click="resetUserPassword(u)"
                    class="rounded border border-slate-200 dark:border-slate-700 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer"
                  >
                    重置密码
                  </button>
                  <button
                    v-if="u.id !== auth.user?.id"
                    type="button"
                    @click="toggleUserActive(u)"
                    class="rounded border px-2.5 py-1 cursor-pointer"
                    :class="
                      u.is_active
                        ? 'border-rose-200 dark:border-rose-900 text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/60'
                        : 'border-emerald-200 dark:border-emerald-900 text-emerald-600 hover:bg-emerald-50 dark:hover:bg-emerald-950/60'
                    "
                  >
                    {{ u.is_active ? '禁用' : '启用' }}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </section>
      </div>
    </div>
  </AppShell>
</template>
