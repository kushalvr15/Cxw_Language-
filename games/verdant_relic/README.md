<p align="center">
  <img src="assets/verdant_relic_logo.jpg" alt="Verdant Relic: Oath of the Falls Logo" width="760">
</p>

# Verdant Relic: Oath of the Falls

A **100% pure CXW** offline 3D Action-RPG with a **16:9 horizontal landscape** renderer, dungeon exploration, monster trophy bounties, Adventurers' Guild progression, Inn food & rest, Smithy sword forging & upgrades, Training Yard drills, and a branching 4-chapter story.

> **Strictly CXW Only**: Every line of game logic, 3D math (SSE2 `f64`), raycaster/software renderer, combat, AI, economy, story, offline save/load, and tests is written in `.cxw` and compiled with `cxw` into a **~116 KB statically linked Linux x86-64 ELF64 binary** (zero libc, zero Rust runtime, zero Python, zero JavaScript, zero external engines).

## Features Implemented & Verified

- **16:9 Horizontal 3D Software Renderer** (`src/renderer3d.cxw`):
  - Full **640×360 24-bit BMP** raycasted screenshots with sky gradient, fluffy cumulus clouds, sunlit cliffs, animated cascading waterfall & mist plume, turquoise lagoon reflections, glowing emerald relic halo, mossy stone archways, classical colonnade pillars, flickering torch braziers, carved monster silhouettes, tapered first-person sword viewmodel, and top-left HP/Stamina/Hunger HUD bars + crosshair.
  - Live **72×40 ANSI 24-bit truecolor** half-block terminal viewport for real-time offline play.
- **7 Interconnected 3D Zones** (`src/world.cxw`):
  1. `Verdant Falls Valley` (waterfall lagoon, emerald relic orb, Mira & explorer partner, mossy stone ruins arch)
  2. `Sunspire Guild Square` (classical limestone courtyard, marble pillars, central fountain, Guild Hall arch)
  3. `Timberhearth Inn` (warm oak interior, stone hearth fireplace, food & rest)
  4. `Ironwood Smithy & Training Yard` (forge, weapon upgrades, martial drills)
  5. `Dungeon F1: Sunken Vestibule` (mossy pillars, Moss Goblins, Crag Wolves, Ruin Skeleton)
  6. `Dungeon F2: Pillared Nave` (grand vaulted hall, Skeletons, Stone Golem)
  7. `Dungeon F3: Wyvern Sanctum` (emerald altar, Stone Golems, **Abyssal Wyvern Boss**)
- **Full Player Control & Combat Accuracy** (`src/combat.cxw`):
  - Camera-relative `W`/`A`/`S`/`D` movement with independent-axis wall/pillar slide collision.
  - `Q`/`E` camera yaw turn, `U` jump with gravity, `L` tactical dodge roll, `P` parry stance.
  - `J` light slash & `K` heavy cleave checked against exact 3D attack range + forward facing cone, stamina cost, hunger modifier, Agility-based critical hits, knockback, and combo tracking.
  - Monster AI aggro/chasing with **telegraphed windup warnings** so players can accurately parry or dodge.
- **Monster Head Trophy & Guild Economy** (`src/economy.cxw`):
  - Defeating monsters awards **XP → Level Up** (restoring HP/Stamina and scaling Max HP, Max Stamina, STR, AGI, DEF) and drops **Monster Heads** (`Goblin`, `Wolf`, `Skeleton`, `Golem`, `Abyssal Wyvern`).
  - Submit heads at the **Adventurers' Guild** to earn exact bounty gold (`25g / 40g / 60g / 110g / 500g`) and rank promotions (`F-Rank Initiate` → `S-Rank Relic Sovereign`).
  - Spend gold at **Timberhearth Inn** (Waterfall Tea, Herb Broth, Roasted Boar, Feast + Bed, Herb Flask) to restore HP, Stamina, Hunger, and gain the Well-Fed buff.
  - Spend gold at **Ironwood Smithy & Training Yard** to buy/equip 6 sword tiers (`Rusty Shortsword` → `Relic Fang`), temper upgrades (`+0` → `+5`), and train `STR` / `AGI` / `DEF` (plus free sparring dummy XP drills).
- **Story & Free Will**: 4-chapter quest line with starting Oath choices (`Protector`, `Fortune-Hunter`, `Relic Scholar`) and unrestricted travel/hunting/respawning.
- **Complete Offline Save/Load** (`src/state.cxw`): Raw Linux syscalls (`SYS_openat`/`SYS_read`/`SYS_write`/`SYS_close`) serialize all 160 state slots with magic header and checksum validation to `save.dat`.

## Rendered Pure-CXW 16:9 3D Screenshots

Generated directly by `./verdant_relic --render-showcase` (**1.49 s** total for all 5 frames):

- `frames/01_verdant_falls.bmp` — Verdant Falls Valley, waterfall, lagoon, glowing emerald relic, Mira & explorer companion
- `frames/02_guild_square.bmp` — Sunspire Guild Square limestone colonnade, fountain, Guild Hall archway
- `frames/03_timberhearth_inn.bmp` — Timberhearth Inn timber planks & glowing hearth fireplace
- `frames/04_dungeon_f1.bmp` — Dungeon F1 mossy pillars, glowing emerald portal, Goblin, Skeleton & Wolf
- `frames/05_dungeon_boss.bmp` — Dungeon F3 Wyvern Sanctum & horned winged Abyssal Wyvern Boss with Verdant Edge

## Controls (Interactive Mode)

| Key | Action |
| --- | --- |
| `W` / `A` / `S` / `D` | Move forward / strafe left / back / strafe right |
| `Q` / `E` | Turn camera left / right |
| `J` / `K` | Light Slash / Heavy Cleave |
| `L` / `P` | Tactical Dodge Roll / Parry Guard |
| `U` / `F` | Jump / Drink Verdant Herb Flask |
| `R` | Talk to Mira (Verdant Falls) / Recover at Inn if defeated |
| `G` / `I` / `T` / `M` | Open Guild / Inn / Smithy & Training / World Travel Map menus |
| `V` / `O` | Save / Load offline progress (`save.dat`) |
| `B` | Capture live 640×360 3D BMP screenshot (`capture.bmp`) |
| `X` | Quit |

## Build, Test & Run

From the repository root (`Cxw_Language-`):

```bash
cargo build --release -p cxw-cli
cd games/verdant_relic

# Type-check all 7 modules
../../target/release/cxw check src/math3d.cxw src/state.cxw src/world.cxw src/combat.cxw src/economy.cxw src/renderer3d.cxw src/main.cxw

# Run native CXW test suite (7/7 passing)
../../target/release/cxw test src/math3d.cxw src/state.cxw src/world.cxw src/combat.cxw src/economy.cxw src/renderer3d.cxw tests/game_tests.cxw

# Compile standalone static release ELF64 binary (~116 KB)
../../target/release/cxw build src/math3d.cxw src/state.cxw src/world.cxw src/combat.cxw src/economy.cxw src/renderer3d.cxw src/main.cxw --release -o ./verdant_relic

# Run interactive offline 3D game
./verdant_relic

# Render all 5 showcase 640x360 16:9 3D BMP screenshots
./verdant_relic --render-showcase

# Run simulation + frame render benchmark
./verdant_relic --bench
```

## Honest Platform Status (`CXW v0.8.0-phase8`)

| Capability | Status | Notes |
| --- | --- | --- |
| Pure `.cxw` static ELF64 (Linux x86-64) | **VERIFIED** | `116 KB` stripped static binary, zero libc/Rust/Python |
| Unit tests & combat/economy/save accuracy | **VERIFIED** | `7 passed, 0 failed` via `cxw test` |
| 16:9 3D software rendering (`640×360` BMP + ANSI) | **VERIFIED** | All 5 scenes rendered cleanly in ~`298 ms/frame` |
| Native Android/iOS APK & touch controls | **NOT SUPPORTED YET** | CXW v0.8.0 emits `E0801` for ARM64/mobile/WASM targets |
| Hardware GPU (Vulkan/OpenGL/Metal) & PBR shaders | **BLOCKED / NOT YET IN CXW** | CXW runtime currently exposes Linux file/stdout/mmap syscalls only |

> **Compiler Note Discovered While Building**: In CXW v0.8.0, functions with more than 8 `f64` parameters encounter a SysV64 stack-offset bug in `compiler/backend/src/lib.rs` (line 399 subtracts `arg_regs.len() == 6` instead of the 8 XMM register count). `src/renderer3d.cxw` cleanly keeps every ray helper at `<= 8` `f64` parameters so 100% of arguments pass in `%xmm0..%xmm7` registers with zero compiler changes required.
