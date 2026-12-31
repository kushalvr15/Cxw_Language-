# CXW UI/UX (`std.ui`) & Animation/Effects (`std.motion`) Libraries

Zero-dependency, pure-CXW libraries for building modern **Mobile, Desktop, Web, and Game UI/UX**, **smooth 60/120fps motion**, and **pooled particle/impact VFX**. Verified natively as static Linux x86-64 ELF64 binaries (`cargo test -p cxw-linker --test ui_motion_library`).

*(Note: `std.game3d.ui` and `std.game3d.animation` remain 100% intact for backwards compatibility.)*

---

## 1. UI & UX Library (`std/ui/`)

| Module | Key Features |
| --- | --- |
| `std/ui/theme.cxw` | 5 preset themes (`THEME_DARK`, `THEME_LIGHT`, `THEME_HIGH_CONTRAST`, `THEME_GLASS_DARK`, `THEME_GLASS_LIGHT`), 12 semantic RGBA color tokens, 4px spacing scale, corner radii, type scale, elevation shadow generator (`0..4`), **WCAG 2.1 luminance & AA/AAA contrast checker**, HSL→RGB conversion, RGBA8 packer, and **CSS custom properties exporter** (`theme_export_css_vars`). |
| `std/ui/layout.cxw` | Responsive **Flexbox row/column solver** (`justify`, `align`, `gap`, `padding`, `flex_grow`), **2D Grid cell solver** (col/row span), Material 3 window **breakpoints** (`COMPACT`/`MEDIUM`/`EXPANDED`/`LARGE`), safe-area insets (notch / gesture bar), and iOS-style **momentum scroll physics** with rubber-band overscroll & scrollbar thumb math. |
| `std/ui/components.cxw` | Retained UX tree with **22 component types** (Panel, Card, Button, IconButton, TextInput, Slider, Toggle, Checkbox, Radio, ProgressBar, RingGauge, TabBar, Modal, Dialog, Toast, Badge, Dropdown, ListItem, NavBar, Tooltip, ScrollView, Skeleton), 8 interaction state flags (`ST_HOVER`, `ST_FOCUSED`, `ST_PRESSED`, `ST_DISABLED`, `ST_SELECTED`, `ST_LOADING`, `ST_ERROR`, `ST_HIDDEN`), 11 ARIA roles, **z-index aware pointer hit-testing**, **focus-trapped modals**, **Tab/Shift-Tab focus traversal**, Slider drag/snap, Toggle flipping, **44px WCAG touch-target audit**, **auto-dismiss Toast queue**, and backend-agnostic **vector draw-command list** (`CMD_ROUND_RECT`, `CMD_GLASS_CARD`, `CMD_SHADOW`, `CMD_PROGRESS_ARC`, `CMD_SHIMMER`, `CMD_FOCUS_RING`). |

## 2. Animation & Effects Library (`std/motion/`)

| Module | Key Features |
| --- | --- |
| `std/motion/easing.cxw` | **19 easing curves** (linear, quad/cubic/quart/sine/expo, back, elastic, bounce), exact **CSS `cubic-bezier(x1, y1, x2, y2)` solver** (Newton-Raphson + bisection fallback), **harmonic spring physics** (SwiftUI/Framer-style with rest-snap threshold), frame-rate-independent `damp_exp`, Unity-style `smooth_damp`, and Material 3 duration tokens (ms). |
| `std/motion/timeline.cxw` | Multi-keyframe scalar tracks (`kf_track_new`, `kf_add_key`, `kf_sample`, `kf_step`) with per-key easing, `WRAP_CLAMP` / `WRAP_LOOP` / `WRAP_PING_PONG`, play/pause/speed/scrub controls, **staggered list entrance** (`stagger_progress`), and `TR_IDLE -> TR_ENTER -> TR_ACTIVE -> TR_EXIT -> TR_UNMOUNTED` transition state machine. |
| `std/motion/effects.cxw` | Zero-alloc **pooled 3D particle system** with O(1) swap-remove compaction, gravity/drag/wind, size- & alpha-over-life, **6 VFX presets** (`FX_SPARKS`, `FX_SMOKE`, `FX_NITRO_FLAME`, `FX_RAIN`, `FX_CONFETTI`, `FX_UI_BURST`), trauma-based **screen shake**, **hitstop** freeze-frame timer, chromatic aberration pulse, vignette flash, **Material click ripple**, **skeleton shimmer sweep**, glow halo falloff, **3D hover parallax card tilt**, shockwave ring, and counter pop scale. |

## Build & Verify
```sh
cxw build --release std/collections/byte_buf.cxw std/game3d/math3d.cxw std/ui/*.cxw std/motion/*.cxw app.cxw -o target/cxw/app
cargo test -p cxw-linker --test ui_motion_library
```

## Honest Status
- **Verified (`VERIFIED`):** All 6 modules compile cleanly and pass 6/6 native x86-64 static ELF64 verification checks (`ui_motion_library`) plus 18/18 checks in `game3d_library`.
- **Rendering note:** `std.ui.components` emits backend-agnostic vector draw commands (`CMD_ROUND_RECT`, `CMD_GLASS_CARD`, etc.) and CSS variables; hardware GPU rasterization on Android Vulkan, iOS Metal, and WebGPU requires host runner shells.
