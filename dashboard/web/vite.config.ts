import { defineConfig } from "vite";

export default defineConfig({
  build: {
    modulePreload: false,
    cssCodeSplit: false,
    rollupOptions: { output: { entryFileNames: "assets/app.js", assetFileNames: "assets/app.css" } },
  },
});
