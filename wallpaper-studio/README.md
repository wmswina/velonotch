# Three.js Living Wallpaper Studio

A production-grade 3D animated desktop wallpaper application built with **Three.js**, **GLSL shaders**, **React**, **TypeScript**, **Vite**, **Tailwind CSS**, **GSAP**, **Zustand**, and **Electron** with native Windows desktop `WorkerW` / Raised `Progman` hosting.

## Features

- **10 Independent 3D Wallpaper Environments** (zero shared templates, procedural geometry & custom GLSL shaders):
  1. `01` **Cyberpunk City** — Neon skyscrapers, animated windows, holographic billboards, flying traffic, reflective wet streets, continuous rain.
  2. `02` **Floating Island** — Sculpted floating island, cascading waterfall, low-poly forest, soaring birds, drifting clouds, sunbeams.
  3. `03` **Liquid Chrome** — Custom GLSL noise-deformed iridescent metallic sculpture with orbiting chrome spheres.
  4. `04` **Deep Space** — Ringed gas giant, animated GLSL nebula dome, orbiting moon, instanced asteroid belt, twinkling starfield.
  5. `05` **Japanese Dream** — Vermilion Torii gate, sakura trees, glowing lanterns, full moon, GLSL reflective water, falling petals.
  6. `06` **Digital Dimension** — Infinite GLSL neon cyber tunnel, pulsing hexagonal rings, rotating wireframe polyhedra, data streams.
  7. `07` **Deep Ocean** — Pulsating bioluminescent jellyfish, schooling fish, kelp, glowing corals, sunlight shafts, rising bubbles.
  8. `08` **Minimalist Mountains** — Layered alpine peaks, shoreline pines, valley mist sheets, mirror lake shader, day/dusk lighting.
  9. `09` **Orbital Machine** — Central pulsating GLSL plasma core surrounded by 4 counter-rotating gyroscopic metallic rings.
  10. `10` **Cosmic Tree** — Luminous floating tree island, faceted levitating crystals, spiraling fireflies, deep starfield.
- **Studio UI**: Dashboard, Gallery (search, category filters, favorites, recent), Live Preview, real-time Customization + Preset manager, Performance Monitor & Quality Presets (`LOW` / `MEDIUM` / `HIGH` + auto-quality), Wallpaper Scheduler (Sequential, Random, Favorites, Day/Night, Playlist), and optional procedural Ambient Audio (disabled by default).
- **Windows Desktop Wallpaper Integration**: Native `Progman` / `WorkerW` embedding behind desktop icons with honest fallback reporting and fullscreen app auto-pause.

## Scripts

```bash
npm install          # Install dependencies
npm run dev          # Launch Vite web studio preview
npm run dev:electron # Build Electron shell and launch desktop studio
npm run test         # Run Vitest unit & scene lifecycle suites
npm run build        # Type-check, build renderer bundle, and build Electron main/preload
npm run package      # Create unpacked Windows directory build
npm run build:win    # Build Windows x64 NSIS installer & portable executable
```
