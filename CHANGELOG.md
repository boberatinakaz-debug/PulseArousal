# Changelog

## v1.1.1 (2026-12-31)
- Moved NPC approach action into the **vanilla unarmed RMB interaction menu** via native `hudPromptFor` (`INPUT_CONTEXT_Y`), showing live chance `Approach (XX%)` / `Подкатить (XX%)`; `J` remains as a fallback hotkey (disabled during OStimGTA scenes).
- Removed the redundant floating `[J]` prompt from the HUD.
- Fixed HUD & Heart visibility: hidden automatically during loading, fades, pause menu, map, phone, cutscenes, character switch, death, shop menus, and other overlays via ViceHook `gameState()` (`VH_STATE_*`).

## v1.1.0 (2026-12-31)
- Added instant **RU / EN interface language switcher** in `Settings -> Controls` (`[General] language=ru|en` in `PulseArousal.ini`).
- Translates all menu tabs, headers, setting rows, HUD statuses, hints, spark/initiative cards, approaching banner, notifications, and overhead markers in real time.
- Kept the 6-tab layout clean with **Log** as strictly the last tab (`Overview -> Heroes -> Settings -> NPC -> Debug -> Log`).
- Added Russian documentation (`README.ru.md`) alongside English `README.md`.

## v1.0.0 (2026-12-31)
- Full rebrand to **Pulse** ecosystem (`PulseArousal.asi`, `PulseArousal_GetExternalApi`, `pulse:*`).
- Balance v1.0 mathematical tuning (growth rates, zone stimuli, taper, Afterglow, approach chance, libido cycle).
- Clean floating **Heart HUD** without background box, featuring high-contrast `%` inside (toggleable in Settings).
- Added **Auto-Exit Scene on Endurance Limit** (stops OStimGTA scene after hero reaches endurance-scaled climax limit; toggleable).
- Added explicit **who is approaching** indicator (sex icon, arousal %, distance, nearby hot NPC count) on Spark/Initiative cards, Approaching banner, Overview tab, and overhead markers.
- Fixed input leak (`Tab`/phone) while menu is open; tabs now switch with `Q`/`E` or `PgUp`/`PgDn`.
- Added debug spawn buttons for aroused NPC (`F`/`M 100%`) and instant flirting pair (`F+M 100%`).
- Direct OStimGTA v5.8+ C-ABI bridge (`OStimGTA_GetExternalApi`) and full `sdk/` release package.
