import { defineStore } from 'pinia';
import { ref } from 'vue';
import { api } from '@/api/client';
import type { DueReminder, ThemeMode, UserSettings } from '@/types/api';

const THEME_STORAGE_KEY = 'mytodo_theme_mode';

function applyThemeClass(mode: ThemeMode) {
  if (typeof document === 'undefined') return;
  const prefersDark =
    typeof window !== 'undefined' &&
    window.matchMedia('(prefers-color-scheme: dark)').matches;
  const isDark = mode === 'dark' || (mode === 'system' && prefersDark);
  document.documentElement.classList.toggle('dark', isDark);
}

export const useSettingsStore = defineStore('settings', () => {
  const settings = ref<UserSettings>({
    theme: (localStorage.getItem(THEME_STORAGE_KEY) as ThemeMode) || 'system',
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

  const loaded = ref(false);
  let reminderInterval: ReturnType<typeof setInterval> | null = null;

  applyThemeClass(settings.value.theme);

  if (typeof window !== 'undefined') {
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
      if (settings.value.theme === 'system') {
        applyThemeClass('system');
      }
    });
  }

  async function fetchSettings() {
    const data = await api.get<UserSettings>('/settings/me');
    settings.value = data;
    loaded.value = true;
    localStorage.setItem(THEME_STORAGE_KEY, data.theme);
    applyThemeClass(data.theme);
  }

  async function updateSettings(patch: Partial<UserSettings>) {
    const updated = await api.patch<UserSettings>('/settings/me', patch);
    settings.value = updated;
    localStorage.setItem(THEME_STORAGE_KEY, updated.theme);
    applyThemeClass(updated.theme);
    return updated;
  }

  async function cycleTheme() {
    const order: ThemeMode[] = ['system', 'light', 'dark'];
    const idx = order.indexOf(settings.value.theme);
    const next = order[(idx + 1) % order.length];
    settings.value.theme = next;
    localStorage.setItem(THEME_STORAGE_KEY, next);
    applyThemeClass(next);
    try {
      await updateSettings({ theme: next });
    } catch {
      // keep local preference even if offline briefly
    }
  }

  async function pollDueReminders() {
    if (!settings.value.web_notification_enabled) return;
    if (typeof Notification === 'undefined' || Notification.permission !== 'granted') return;
    try {
      const dueList = await api.get<DueReminder[]>('/reminders/due');
      for (const item of dueList) {
        new Notification(`待办提醒：${item.title}`, {
          body: item.description || '已到设定提醒时间',
          icon: '/pwa-192x192.png',
        });
      }
    } catch {
      // ignore transient network errors
    }
  }

  function startReminderPolling() {
    if (reminderInterval) return;
    void pollDueReminders();
    reminderInterval = setInterval(() => {
      void pollDueReminders();
    }, 30_000);
  }

  function stopReminderPolling() {
    if (reminderInterval) {
      clearInterval(reminderInterval);
      reminderInterval = null;
    }
  }

  return {
    settings,
    loaded,
    fetchSettings,
    updateSettings,
    cycleTheme,
    startReminderPolling,
    stopReminderPolling,
  };
});
