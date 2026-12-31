import { fileURLToPath } from "node:url"
import tailwind from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vite"

// The build goes to apps/ui/dist. While working on the interface run `bun run dev`; data comes from the app on port 4870.
const may = { target: "http://127.0.0.1:4870", changeOrigin: true }
export default defineConfig(({ command }) => ({
  base: command === "build" ? "/dist/" : "/",
  plugins: [react(), tailwind()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  server: { proxy: { "/api": may, "/p/": may, "/fonts": may } },
  build: {
    outDir: process.env.SK_RA ?? "dist",
    emptyOutDir: true,
    rollupOptions: { output: { entryFileNames: "app.js", assetFileNames: "app[extname]" } },
  },
}))
