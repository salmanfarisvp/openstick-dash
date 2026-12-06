import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// `npm run dev` proxies the API to the stick, so the UI can be worked on from the Mac.
const STICK = process.env.STICK || 'https://192.168.68.62'

export default defineConfig({
  plugins: [svelte()],
  build: { target: 'es2020', cssCodeSplit: false, assetsInlineLimit: 0 },
  server: { proxy: { '/api': { target: STICK, changeOrigin: true, secure: false } } },
})
