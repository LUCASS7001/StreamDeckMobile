import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

export default defineConfig({
  plugins: [solid()],
  clearScreen: false,
  server: { port: 5174, strictPort: true, fs: { allow: ["..", "../.."] } },
  build: { target: "es2022", assetsInlineLimit: 0 },
});
