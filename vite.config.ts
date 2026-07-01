import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath } from "node:url";
import { relative, sep } from "node:path";

const host = process.env.TAURI_DEV_HOST;
const projectRoot = fileURLToPath(new URL(".", import.meta.url));
const frontendWatchRoots = ["src", "public"];

function ignoreNonFrontendPath(path: string): boolean {
  const relativePath = relative(projectRoot, path).split(sep).join("/");
  if (!relativePath || relativePath === "index.html") return false;

  return !frontendWatchRoots.some(
    (root) => relativePath === root || relativePath.startsWith(`${root}/`),
  );
}

export default defineConfig(async () => ({
  plugins: [tailwindcss(), svelte()],
  resolve: {
    alias: {
      $lib: fileURLToPath(new URL("./src/lib", import.meta.url)),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ignoreNonFrontendPath },
  },
}));
