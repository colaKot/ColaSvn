import { createApp } from "vue";
import App from "./App.vue";
import TaskWindow from "./components/TaskWindow.vue";
import "./style.css";
import "./styles/ui.css";
import { initDomI18n, initI18n } from "./i18n";
import { initLogStyleSync } from "./logStyles";

(async () => {
  await initI18n();
  initLogStyleSync();
  const params = new URLSearchParams(window.location.search);
  const task = params.get("task");
  createApp(task ? TaskWindow : App).mount("#app");
  initDomI18n();
})();