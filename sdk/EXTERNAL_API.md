# Pulse Arousal External API (Platform Guide v1)

`PulseArousal` is the physiological core of the **Pulse** ecosystem — an open platform that other `.asi` plugins (`PulseDirector`, `AxonWeb`, `AxonDebt`, etc.) and Lua/Luau/JS scripts can query, control, and react to.

## 1. C ABI (`sdk/pulse_arousal_api.h`)

Include `sdk/pulse_arousal_api.h` and resolve `PulseArousal_GetExternalApi(1)` dynamically from `PulseArousal.asi`.

```cpp
#include "pulse_arousal_api.h"

HMODULE mod = GetModuleHandleW(L"PulseArousal.asi");
auto getApi = mod ? reinterpret_cast<const PulseArousalExternalApi*(__cdecl*)(uint32_t)>(
                        GetProcAddress(mod, PULSE_AROUSAL_API_EXPORT))
                  : nullptr;
const PulseArousalExternalApi* pa = getApi ? getApi(PULSE_AROUSAL_API_VERSION) : nullptr;
if (pa) {
    float arousal = pa->GetArousal(PA_ACTOR_ACTIVE_HERO, 0);
    pa->ModArousal(PA_ACTOR_ACTIVE_HERO, 0, +12.5f);
}
```

## 2. Outgoing ViceHook Bus Events

- `pulse:stage_changed` — `{"event":"stage_changed","actor":"hero:Lucia","hero":true,"stage":"Hot","stageId":3,"arousal":72.4}`
- `pulse:peak_reached` — `{"event":"peak_reached","actor":"hero:Lucia","hero":true,"arousal":91.0}`
- `pulse:released` — `{"event":"released","actor":"hero:Lucia","hero":true,"intensity":1.20,"drop_amount":68.4,"afterglow_min":82.5,"session":1,"arousal":16.2}`
- `pulse:adrenaline_changed` — `{"event":"adrenaline_changed","actor":"hero:Lucia","hero":true,"paused":true}`
- `pulse:mutual_spark` — `{"hero":"Lucia","hero_arousal":80.0,"npc_arousal":75.0,"source":"mutual|npc_initiative"}`
- `pulse:spark_accepted` / `pulse:spark_declined`
- `pulse:approach_result` — `{"accepted":true,"chance":0.72,"roll":0.31}`
- `pulse:partner_call` — `{"caller":"Lucia","arousal":88.0}`
- `pulse:query_result` — response to `pulse:cmd_query`

## 3. Incoming ViceHook Bus Commands

- `pulse:cmd_set` — `{"actor":"hero","value":75}`
- `pulse:cmd_mod` — `{"actor":"hero","delta":15}`
- `pulse:cmd_release` — `{"actor":"hero","intensity":1.2,"endurance":1.0}`
- `pulse:cmd_adrenaline` — `{"actor":"hero","active":true}`
- `pulse:cmd_pin` — `{"actor":"npc:12345","pin":true}`
- `pulse:cmd_query` — `{"id":1,"actor":"hero"}` (emits `pulse:query_result`)

## 4. Config & Persistence

- Settings: `mods\PulseArousal.ini` (auto-reads legacy `mods\ViceArousal.ini` if the new file does not exist yet).
- Hero state: `mods\PulseArousal_state.ini` (auto-reads legacy `mods\ViceArousal_state.ini` if the new file does not exist yet).