import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [vue()],
  // Pages are served by the Rust server and load modules from here.
  server: { port: 5173, strictPort: true, origin: "http://localhost:5173" },
  test: {
    environment: "jsdom",
    // vael-ui imports its own CSS, which Node cannot load by itself.
    server: { deps: { inline: ["vael-ui"] } },
  },
});
