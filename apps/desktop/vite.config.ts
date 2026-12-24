import solid from "@solidjs/vite-plugin";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

// Tauri 开发/打包环境变量前缀（dev-design §2.2）
export default defineConfig(({ mode }) => ({
  resolve: { tsconfigPaths: true },
  plugins: [solid(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
  envPrefix: ["VITE_", "TAURI_"],
  build: {
    target: "safari14",
    sourcemap: mode !== "production",
  },
}));
