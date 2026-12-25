import { defineConfig, type Plugin, type UserConfig } from "vite";
import { build } from "esbuild";
import vue from "@vitejs/plugin-vue";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

// Bundle the guest as data. No application module imports its exports or
// evaluates artifact code. Only the disposable interpreter loads this text.
type Observe = (id: string, bundle: string) => void;
function guestBundle(observe?: Observe): Plugin {
  return {
    name: "uaw-guest",
    enforce: "pre",
    async load(id) {
      if (!/\/preview\/(?:guest|mermaid)\.js\?raw$/.test(id)) return;
      const result = await build({
        entryPoints: [id.split("?")[0]],
        bundle: true,
        minify: true,
        platform: "browser",
        format: "iife",
        write: false,
        metafile: !!observe,
      });
      if (observe && result.metafile) {
        for (const output of Object.values(result.metafile.outputs)) {
          for (const [input, { bytesInOutput }] of Object.entries(output.inputs)) {
            if (bytesInOutput) observe(input, id.endsWith("guest.js?raw") ? "guest" : "diagram");
          }
        }
      }
      return "export default " + JSON.stringify(result.outputFiles[0].text);
    },
  };
}

// https://vite.dev/config/
export const appConfig = (observe?: Observe): UserConfig => ({
  plugins: [vue(), guestBundle(observe)],
  worker: {
    plugins: () => [guestBundle(observe)],
    rollupOptions: { output: { inlineDynamicImports: true } },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
});

export default defineConfig(appConfig());
