import { createRouter, createWebHistory } from 'vue-router';
import { useAuthStore } from '@/stores/auth';
import LoginView from '@/views/LoginView.vue';
import NotesView from '@/views/NotesView.vue';
import TodosView from '@/views/TodosView.vue';
import TrashView from '@/views/TrashView.vue';
import SettingsView from '@/views/SettingsView.vue';
import ShareView from '@/views/ShareView.vue';
import DriveView from '@/views/DriveView.vue';
import DriveShareView from '@/views/DriveShareView.vue';

const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/login', name: 'login', component: LoginView, meta: { public: true } },
    { path: '/share/:token', name: 'share', component: ShareView, meta: { public: true } },
    { path: '/drive-share/:token', name: 'drive-share', component: DriveShareView, meta: { public: true } },
    { path: '/', redirect: '/notes' },
    { path: '/notes', name: 'notes', component: NotesView },
    { path: '/todos', name: 'todos', component: TodosView },
    { path: '/drive', name: 'drive', component: DriveView },
    { path: '/trash', name: 'trash', component: TrashView },
    { path: '/settings', name: 'settings', component: SettingsView },
    { path: '/:pathMatch(.*)*', redirect: '/notes' },
  ],
});

router.beforeEach(async (to) => {
  if (to.name === 'share' || to.name === 'drive-share') {
    return true;
  }
  const auth = useAuthStore();
  if (!auth.initialized) {
    await auth.restoreSession();
  }
  if (!to.meta.public && !auth.isLoggedIn) {
    return { name: 'login', query: { redirect: to.fullPath } };
  }
  if (to.name === 'login' && auth.isLoggedIn) {
    return { name: 'notes' };
  }
  return true;
});

export default router;
