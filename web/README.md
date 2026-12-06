# openstick-dash web app

Svelte 5 + Vite. `npm run dev` serves it on this computer and forwards `/api` to the stick
(`STICK=https://host npm run dev` for another stick). `npm run build` writes `dist/`, which the
Rust binary embeds. See the main [README](../README.md).
