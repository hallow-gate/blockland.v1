# Blockland

    web/          the game (HTML + three.js). Rendering, input, audio, UI and prediction all run here, in the app/browser
    server/       NEW  Rust game server (survival, Magic Arena, Rift Arena 5v5) - authoritative simulation
    desktop/      NEW  Windows + macOS app (Electron, works on macOS 10.13 High Sierra / MacBook 2011)
    src-tauri/    Android wrapper (Tauri) - unchanged
    android/      full screen activity - unchanged
    legacy-node/  the original Node.js servers (kept for reference / rollback, and for the parity tests)
    render.yaml   Render blueprint (one free web service = game server + website)

## What runs where
| | Where | Why |
|---|---|---|
| Rules, damage, spells, minions, jungle, fog of war, bots, gold, pathfinding | **Rust server** | one source of truth, no cheating, cheap |
| Worlds / rooms, reconnect, rate limiting, caps | **Rust server** | each world is its own task: a busy or crashing world cannot affect another |
| Rendering, meshes, particles, lighting, audio, input, UI | **App / browser** | needs the GPU, costs the server nothing |
| Terrain + trees | **Both** (same formulas / seeds; the server only validates) | verified identical by tests |

## Worlds and many players
* Survival and Magic Arena: up to 20 players per world, Rift Arena: up to 10 humans per match (bots fill the rest).
* Worlds are created on demand, filled lowest-id first, and closed when empty. Every world is an independent task.
* **Named worlds** for friends: add `world=NAME` to the server URL, e.g. `index.html?ws=wss://YOUR-SERVER/?world=friends`
  (letters, digits, `-`, `_`, up to 24 chars). Everyone using the same name lands in the same world(s).
* Reconnects keep the player (`sid`), exactly like before.
* Protection: `MAX_CONNS`, `MAX_ROOMS`, `MAX_CONNS_PER_IP`, bounded send queues, per-connection rate limit, heartbeat.
  When full the server answers `{"t":"full"}`.
* `GET /stats` shows worlds, players and per-step simulation cost. `GET /healthz` is the health check.

## Deploy on Render (free tier)
One service hosts **both** the game server and the website (the Rust server also serves `web/`, gzip-compressed).
1. Push this repo to GitHub.
2. Render > **New > Blueprint** > pick the repo (uses `render.yaml`).
   *Already have a Node service (`blockland-ku3v`)?* Open it > Settings: set **Language = Docker**,
   **Dockerfile Path = `./server/Dockerfile`**, **Docker Build Context = `.`**, **Health Check Path = `/healthz`**, then redeploy.
   Keeping the same service name keeps `wss://blockland-ku3v.onrender.com` working for the website, the APK and the desktop app.
3. The separate Rift service (`blockland-rift`) is no longer needed: Rift runs on the same server (`/rift`). Delete it to save free hours.

Free-tier facts to plan around (Render, not this code): the service sleeps after ~15 min without traffic (first player waits
~1 min for it to wake), 0.1 CPU, 512 MB RAM, 100 GB/month outbound traffic. Nothing is stored on disk, so a restart
simply ends the running matches.

Environment variables: `PORT` (set by Render), `MAX_CONNS` (4000), `MAX_ROOMS` (120), `MAX_CONNS_PER_IP` (100),
`WEB_DIR` (serve the website from this folder), and for testing `SPEED`, `PRE_S`, `START_LVL`, `BH_LOCK_S`.

### Measured capacity (this sandbox: 1 core, loopback, synthetic clients)
* 400 players at once (10 Rift matches + 10 survival + 5 magic worlds): **~21 % of one core, 62 MB RAM**.
  The original Node servers under the same load: ~23 % CPU and **203 MB** RAM across their two processes.
* Simulation itself is tiny (~40-70 microseconds per world per 50 ms step); the rest is JSON building and sockets.
* Traffic is the real limit on the free plan: about 11 KB/s per Rift player and up to ~22 KB/s per survival/Magic player
  when everybody stands together, so 100 GB/month is roughly **1,500-2,500 player-hours**.
* Plan for roughly **100-150 simultaneous players on the free tier** (0.1 CPU); a paid plan scales much further because
  worlds run in parallel on multiple cores. These numbers are extrapolated, not measured on Render itself.

## Desktop app (Windows + macOS)
Built by GitHub Actions (`.github/workflows/desktop.yml`): push to `main` or run it manually, then download
**Blockland-windows** (`.exe` installer, 64 and 32 bit, + portable) and **Blockland-macos** (`.dmg` / `.zip`, Intel build).

* **Why Electron, not Tauri, for desktop:** Tauri uses the operating system's web view. On High Sierra that is Safari 13
  (WebGL 1 only, older JavaScript). Electron ships its own Chromium, so the game runs the same everywhere.
  The app is pinned to **Electron 26**, the last version that still supports **macOS 10.13 High Sierra** (MacBook 2011).
* The Mac build is **Intel (x64)** and unsigned: first launch = right-click the app > **Open** (or
  `xattr -cr /Applications/Blockland.app`). On Apple Silicon Macs it runs through Rosetta.
* Windows 10+ . (Windows 7/8 would need Electron 22 - change `electron` in `desktop/package.json` if you need it.)
* Old GPUs (2011 MacBook: Intel HD 3000 / Radeon HD 6xxx) are let through Chromium's GPU blocklist so you get WebGL
  instead of slow software drawing. Expect modest frame rates on that hardware; use a smaller window if it feels slow.
* Server override: `Blockland --ws=wss://other-server` or the `BLOCKLAND_WS` environment variable.
* Run locally: `cd desktop && npm ci && npm start`.

## Develop / test the server
    cd server
    cargo run --release                 # port 3000 (PORT=...)   add WEB_DIR=../web to serve the site too
    cargo test --release                # map, definitions and obstacles must equal the Node output; bot matches run end to end

Parity tools (need `cd legacy-node && npm install`): `server/tools/parity.js` drives scripted clients against the old
Node servers and the Rust server and diffs every message structure; `loadtest.js` / `longrun.js` produce the numbers above.
Balance data lives in `server/data/*.json` (extracted from the Node sources with `server/tools/extract-data.js`).

## Android APK
Unchanged: see `.github/workflows/android.yml` (secrets `KEYSTORE_BASE64` / `KEYSTORE_PASSWORD` keep the signing key).
The game talks to `wss://blockland-ku3v.onrender.com`; Rift Arena now uses `/rift` on that same server.
