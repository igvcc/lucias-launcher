# Lucias

**Lucias** is a Windows PC compatibility and GPU translation layer for Xbox Series X|S titles, bundled into a single standalone executable (`lucias.exe`) with a built-in GUI launcher, embedded live console, in-game overlays, and mod menu.

Repository: **https://github.com/igvcc/lucias-launcher**

Discord: **https://discord.gg/tXEKpwrbb8**: help, test reports and news.

> **Legally obtained games only.** This repository contains no game files, copyrighted assets, or keys. You must supply your own legally dumped Xbox Series files (`game_scarlett_master.exe` and game data). Lucias is not affiliated with or endorsed by Microsoft, NVIDIA, AMD, or any game publisher.

---

## Features

- **Single-EXE GUI Launcher & Embedded Console (`lucias.exe`)**: Double-click to open the native Win32 launcher (Display & Upscaling, Performance & Anti-Stutter, Paths & Profiles, Live Console). Also supports full CLI invocation (`lucias.exe play ...`).
- **In-Game Overlays**:
  - **`F1` — Settings Menu**: Adjust resolution presets, console profile (Series S / Series X), DLSS / FSR 3 upscaling, Frame Generation, MFG Unlocker, texture streaming budget, and UI language on the fly.
  - **`F3` — Performance & Telemetry HUD**: Real-time FPS, frame time, longest frame, GPU busy time, VRAM/RAM usage, and live shader pipeline compilation counter.
  - **`F4` — Mod Menu (`lucias-menu`)**: Integrated in-game trainer and quick actions.
- **NVIDIA DLSS & AMD FSR 3 Support**:
  - **RTX 40 / 50**: Native DLSS Super Resolution + DLSS Frame Generation (up to Multi-Frame Generation on RTX 50).
  - **RTX 20 / 30**: Native DLSS Super Resolution + AMD FSR 3 Frame Generation (or DLSS Frame Generation via third-party [MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker)).
- **Persistent Host Pipeline Cache & Pre-Warming**: Compiles and caches host D3D12 pipelines (`~2 ms` per pre-loaded pipeline) with a dedicated progress window (`Preparing shaders`) to minimize in-game shader stutter.

---

## Benchmark Results (Verified Test Rig)

Measured in active gameplay (`>1,000 draws/frame`, 115 logged intervals) from `lucias-play-20261204-180211-21664.log`:

### Test System
| Component | Specification |
| --- | --- |
| **GPU** | NVIDIA GeForce RTX 3070 8 GB (Driver `621.47`) |
| **CPU** | AMD Ryzen 9 5900X 12-Core @ 4.39 GHz (24 Threads) |
| **RAM** | 16 GB DDR4-3000 (2 sticks) |
| **Profile** | Xbox Series S (`--series-s`) |
| **Resolution** | Scene `1280x720` -> Output `1920x1080` (`1080to1440` preset) |
| **Upscaling** | NVIDIA DLSS Quality (`Streamline 2.14.16` / `NGX 310.9.16`) |
| **Ray Tracing / FG** | Off |

### Measured Performance
| Metric | Result |
| --- | --- |
| **Average FPS (in-game)** | **21.7 FPS** |
| **Steady-State Gameplay** | **22.8 – 25.7 FPS** (`~4,500` draws/frame) |
| **Peak In-Game FPS** | **33.0 FPS** |
| **Average Frame Time** | **51.3 ms** (`41.4 – 44.6 ms` steady-state median) |
| **1% Low (p99 steady-state)** | **17.7 FPS** (`56.6 ms` median p99; **20.2 – 22.0 FPS** / `45.4 – 49.5 ms` after shader warm-up) |
| **Shader Pipeline Cache** | `2,697` pre-loaded (`~2 ms/each`), `3,244` compiled (`910 MB`), `0` host pipeline failures |
| **Dropped Direct Draws** | `0` |

### Latest measurements (2026-12-04, same rig, automated runs)

Unattended runs (`scripts\bench.ps1`: the same save, standing in the same spot, 30 s warm-up then 90 s measured, about 6,200 draws/frame), Series S profile, DLSS Performance, two runs per setting:

| Setting | FPS (run 1 / run 2) | Mean |
| --- | --- | --- |
| **Current defaults** (`LUCIAS_SUBMIT_SPLIT=2`) | 23.4 / 23.2 | **23.3** |
| `LUCIAS_SUBMIT_SPLIT=0` | 20.9 / 22.4 | 21.7 (-7 %) |
| `LUCIAS_SWEEP_OFF_THREAD=1` | 20.9 / 22.3 | 21.6 (-7 %) |
| DLSS Frame Generation 2x (MFG Unlocker) | 20.8 rendered + 1,691 generated of 1,835 frames | |

In a heavier scene (~10,000 draws/frame) the defaults gave 18.3 FPS and `LUCIAS_CARD_ALL=0` 16.6 (-9 %): keep it on.

**What limits the frame rate:** the processor, not the graphics card. The thread that sends work to the card is busy 38-43 ms of a 43-55 ms frame, while the card works 0.5-2 ms. A faster GPU or a lower DLSS mode does not add frames, so **DLSS Quality looks better at the same FPS** than Performance.

### Steady frame rate with frame generation (2026-12-05)

F4 > Settings > Display. The game renders at a fixed rate and DLSS frame generation (2x) makes the rest, so a new frame reaches the screen at an even pace. Measured on the same rig (DLSS Quality, 180 s each, unattended):

| Mode | Rendered fps | Shown | Hitches / min | Frame-to-frame variability | CPU / GPU busy |
| --- | --- | --- | --- | --- | --- |
| Frame gen 2x, no cap | 23.4 (varies) | ~47, uneven | 7 | 26.9 ms | 67 % / 89 % |
| **Steady 40** (EXP) | 20 | ~40 | 1.3 | 8.1 ms | 58 % / 76 % |
| **Steady 30** | 15 | ~30 | 0 | 4.0 ms | 40 % / 56 % |

### F4 Tuning page (live, saved for the next start)

F4 > Settings > Tuning changes speed and memory settings while the game runs, and each change is kept in `lucias-settings.txt`. Items marked **EXP** are experiments. Findings on the test rig (16 GB RAM, 8 GB card):

- **Texture room on the card** 80-85 % and **Texture copies kept in RAM** 1000-2000 MB kept memory in check; at 95 % the card overflowed into system memory and fps fell in long sessions.
- **Max wait for new screen effects** (e.g. 500 ms) turns multi-second freezes in new places (a new full-screen effect's shader compiling, 0.7-1.8 s each) into a moment without that effect.
- **Audio decoder priority**: highest is now the default (a voice's ring was found empty 13 % of the time at above-normal, 6 % at highest).
- **EXP (next start)** switches pack small, slots off the line thread, release idle mirrors, lazy copy-back and due index together saved about 230 MB of video memory with no loss. **Present queue: leave off** (frame-to-frame variability 4.5 -> 38 ms).

### Recent progress

- **One pipeline cache with MFG Unlocker.** The mod makes the card look like an RTX 4090, and the cache was kept apart under that name, so the game compiled pipelines in play whenever the mod was on. The card's own cache is used now: with frame generation through the mod the 1.16 GB cache loaded and nothing was compiled in play.
- **`LUCIAS_SUBMIT_SPLIT=2` is on by default.** Measured above: +7 % against off.
- **Fewer stalls in play.** Pipeline compiles no longer queue one at a time under low free RAM (compile waits 82 s -> 0.4 s a session), host copies of buffers are made outside a global lock (a 14 ms convoy of ten threads in a profile), and the warm-up is kept per shader translator instead of per exe.
- **F4 menu fixes.** FPS cap, world speed and slow motion work; the wanted level is shown as asked while the game applies it (it never applies inside a safehouse).
- **Ryzen 5000 build** (launcher, Performance tab): `lucias-zen3.exe`, built by `scripts/build-zen3.ps1`; not published, it needs a Zen 3-class CPU.
- **The diagnostics build compiles again** (`cargo build --profile diag -p lucias --features diagnostics`), so `scripts\bench.ps1` can drive the menus and measure on its own.

> **Note on 8 GB VRAM cards:** Keeping Ray Tracing off and using the `Series S` profile with a `3000 MB` soft texture budget (`LUCIAS_TEXTURE_SOFT_MB=3000`) keeps VRAM pressure stable and avoids heavy PCIe paging stutters.

---

## Quick Start

### Option 1: Prebuilt `lucias.exe`
1. Clone or download [`lucias.exe`](https://github.com/igvcc/lucias-launcher/blob/main/lucias.exe) from **https://github.com/igvcc/lucias-launcher**.
2. Copy `lucias.exe` into your legally dumped Xbox Series game directory, right next to `game_scarlett_master.exe`.
3. Double-click `lucias.exe` to open the launcher, configure your profile/DLSS/resolution, and click **Play**.

### Option 2: CLI Usage
```powershell
.\lucias.exe play .\game_scarlett_master.exe --series-s --res 1080to1440 --dlss quality
```

---

## Building from Source

Requires the Rust toolchain specified in `rust-toolchain.toml` and Windows 10/11 (x64):

```powershell
git clone https://github.com/igvcc/lucias-launcher.git
cd lucias-launcher
cargo build --release --locked -p lucias
```

The compiled binary will be output to `target\release\lucias.exe`.

---

## Troubleshooting & Logs

Logs are written automatically to `%LOCALAPPDATA%\lucias\logs\`:
- **Play log**: `lucias-play-<date>-<time>-<pid>.log`
- **Crash log**: `%LOCALAPPDATA%\Lucias\data\<title-id>\crashes.log`

---

## Credits & Licensing

- **Upstream Base**: [Darner](https://github.com/tyr0nsur/Darner) & [XCL](https://github.com/ivall/xcl) (`GPL-2.0-only`)
- **NVIDIA Streamline / DLSS**: [NVIDIA-RTX/Streamline](https://github.com/NVIDIA-RTX/Streamline) (downloaded separately under NVIDIA's license)
- **AMD FidelityFX SDK / FSR 3**: [GPUOpen-LibrariesAndSDKs/FidelityFX-SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) (downloaded separately under AMD's license)
- **MFG Unlocker (optional third-party mod)**: [dashdogy/MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker)

See [LICENSE](LICENSE) for full license details.
