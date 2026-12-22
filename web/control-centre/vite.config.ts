import { defineConfig } from "vite";

// The NIRAPAD API runs as a separate process (crates/server, LISTEN_ADDR default 127.0.0.1:8080).
// In development the Vite server forwards API calls so the session cookie stays same-origin.
const apiOrigin = process.env.NIRAPAD_API_ORIGIN ?? "http://127.0.0.1:8080";

export default defineConfig({
  server: {
    port: 5173,
    proxy: {
      "/v1": { target: apiOrigin, changeOrigin: false },
      "/health": { target: apiOrigin, changeOrigin: false },
    },
  },
  test: {
    include: ["tests/**/*.test.{ts,tsx}"],
  },
});
