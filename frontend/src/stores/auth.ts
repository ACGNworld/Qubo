import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import { api, setStoredToken } from '@/api/client';
import type { AuthConfig, AuthResponse, UserInfo } from '@/types/api';

export const useAuthStore = defineStore('auth', () => {
  const user = ref<UserInfo | null>(null);
  const initialized = ref(false);
  const allowRegister = ref(false);

  const isLoggedIn = computed(() => user.value !== null);
  const isAdmin = computed(() => user.value?.role === 'admin');

  async function fetchAuthConfig() {
    try {
      const cfg = await api.get<AuthConfig>('/auth/config');
      allowRegister.value = cfg.allow_register;
    } catch {
      allowRegister.value = false;
    }
  }

  async function restoreSession() {
    if (initialized.value) return;
    try {
      user.value = await api.get<UserInfo>('/auth/me');
    } catch {
      user.value = null;
    } finally {
      initialized.value = true;
    }
  }

  async function login(username: string, password: string) {
    const res = await api.post<AuthResponse>('/auth/login', {
      username,
      password,
      device_info: navigator.userAgent.slice(0, 140),
    });
    setStoredToken(res.token);
    user.value = res.user;
    initialized.value = true;
  }

  async function register(username: string, password: string) {
    const res = await api.post<AuthResponse>('/auth/register', { username, password });
    setStoredToken(res.token);
    user.value = res.user;
    initialized.value = true;
  }

  async function logout() {
    try {
      await api.post('/auth/logout');
    } finally {
      setStoredToken(null);
      user.value = null;
    }
  }

  async function logoutOthers() {
    await api.post('/auth/logout-others');
  }

  async function changePassword(oldPassword: string, newPassword: string) {
    await api.put('/auth/password', {
      old_password: oldPassword,
      new_password: newPassword,
    });
  }

  return {
    user,
    initialized,
    allowRegister,
    isLoggedIn,
    isAdmin,
    fetchAuthConfig,
    restoreSession,
    login,
    register,
    logout,
    logoutOthers,
    changePassword,
  };
});
