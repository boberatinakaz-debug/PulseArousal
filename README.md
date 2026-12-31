# Pulse Arousal (v1.1.1)

> **Language:** **English** | [**Русский (README.ru.md)**](README.ru.md)

Open arousal & physiology framework for **Grand Theft Auto VI** (**ViceHook**). Part of the **Pulse** ecosystem.

---

## Download & Install (For Players)

> **Do NOT click "Code -> Download ZIP"** — that only downloads source code.
> Go to **[Releases](https://github.com/boberatinakaz-debug/PulseArousal/releases/latest)** and download **`PulseArousal_v1.1.1.zip`**.

### Requirements
- **ViceHook 0.33.0+**
- *(Optional, recommended)* **OStimGTA v5.8.0.3+** — full real-time C-ABI integration (auto-detected; fallback log reader on older versions).

### Installation
1. Download **`PulseArousal_v1.1.1.zip`** from **[Releases](https://github.com/boberatinakaz-debug/PulseArousal/releases/latest)**.
2. Extract the **`mods/`** folder (`PulseArousal.asi` and `PulseArousal.ini`) into your game's `mods/` directory.
3. Launch the game and press **`]`** (RU: **`Ъ`**) to open the Pulse menu.
4. *(Upgrading from old `ViceArousal`)*: delete `ViceArousal.asi` from `mods/`. Existing `ViceArousal.ini` and `ViceArousal_state.ini` are imported automatically.

---

## Default Controls

| Key | Action |
|---|---|
| **`]`** (`Ъ`) | Open / close Pulse menu |
| **`Q`** / **`E`** or **`PgUp`** / **`PgDn`** | Switch menu tabs |
| **`A`** / **`D`** | Switch Settings category |
| **`Arrows`** / **`Enter`** / **`Esc`** | Navigate and adjust values |
| **Hold `RMB` (unarmed)** | Open vanilla NPC interaction prompt with **`Approach (XX%)`** |
| **`J`** | Fallback approach hotkey *(automatically disabled during OStimGTA scenes)* |
| **`Y`** / **`N`** | Accept / decline Mutual Spark or NPC Initiative |
| **`K`** | Partner call hint when arousal >= 75% |

---

## Key Features
- **Physiology Core (`pulse_core`)**: arousal, dynamic libido cycle, endurance, session fatigue, differentiated Afterglow recovery, combat/wanted adrenaline pause, clothing & zone stimuli.
- **Balance v1.0**: non-linear tapering above 65% and 85%; idle growth caps at 88% so reaching 100% requires real stimuli (club/beach, swimwear/revealing outfits, alcohol, spark, scene).
- **Peak State (90-100%)**: pulsing screen vignette, gradual stamina recharge reduction (cleanly restored outside peak/in combat/in scenes/on unload), impatience tracker.
- **Minimalist Heart HUD**: floating liquid-filled heart with crisp percentage inside (toggleable in Settings). Dynamic mode always keeps >=70% visible; Off hides everything. Automatically hidden during loading, pause menu, map, phone, cutscenes, and overlays.
- **OStimGTA v5.8+ Direct C-ABI Bridge**: reads real-time scene/excitement/climax events via `OStimGTA_GetExternalApi`, prevents `J` photo-mode conflict, and supports **Auto-Exit on Endurance Limit** (toggleable).
- **NPC Systems**: mutual spark (`[Y]`/`[N]`), real NPC approach initiative (shows exact sex icon, arousal %, distance, and nearby hot NPC count), autonomous NPC-to-NPC social flirting (auto-upgrades to background OStim scenes once `OSTIM_CAP_START_BACKGROUND` is enabled in OStimGTA).
- **Glassmorphism Menu**: 6 structured tabs (`Overview`, `Heroes`, `Settings`, `NPC`, `Debug`, `Log`) with full input blocking while open.

---

## For Modders / Integrators (Open SDK)
- C-ABI export: `PulseArousal_GetExternalApi` — see [`sdk/pulse_arousal_api.h`](sdk/pulse_arousal_api.h) and [`sdk/EXTERNAL_API.md`](sdk/EXTERNAL_API.md).
- ViceHook Event Bus: outgoing `pulse:*` events and incoming `pulse:cmd_*` commands.
- Persistent state: `mods/PulseArousal_state.ini`.

## Building from Source
~~~bash
# Expects ViceHook Rust SDK at ../_sdk/vicehook/sdk/rust/vicehook
cargo test
cargo build --release
~~~

## License
MIT License — see [`LICENSE`](LICENSE).