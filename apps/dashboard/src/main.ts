import { createInertiaApp } from "@inertiajs/vue3";
import { createApp, h, type DefineComponent } from "vue";
import AppRoot from "./components/AppRoot.vue";
import "./style.css";

const pages = import.meta.glob<{ default: DefineComponent }>(
  "./pages/**/*.vue",
);

void createInertiaApp({
  title: (title) => (title ? `${title} · suzzai` : "suzzai"),
  // Inertia's progress bar injects a <style> tag, which our CSP blocks.
  progress: false,
  resolve: async (name) => {
    const load = pages[`./pages/${name}.vue`];
    if (!load) throw new Error(`Unknown page: ${name}`);
    return (await load()).default;
  },
  setup({ el, App, props, plugin }) {
    createApp({ render: () => h(AppRoot, () => h(App, props)) })
      .use(plugin)
      .mount(el);
  },
});
