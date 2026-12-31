// sdk/pulse_arousal_api.h - Pulse Arousal External Integration API (C ABI, version 1).
//
// Lets any third-party GTA VI plugin (Pulse Director, AxonWeb, AxonDebt, romance/economy mods)
// read and modify arousal, libido, afterglow, adrenaline, and subscribe to Pulse events.
//
//   typedef const PulseArousalExternalApi* (__cdecl *PulseArousalGetApiFn)(uint32_t wantedVersion);
//   HMODULE mod = GetModuleHandleW(L"PulseArousal.asi");
//   auto get = mod ? (PulseArousalGetApiFn)GetProcAddress(mod, PULSE_AROUSAL_API_EXPORT) : nullptr;
//   const PulseArousalExternalApi* pa = get ? get(PULSE_AROUSAL_API_VERSION) : nullptr;
//
#ifndef PULSE_AROUSAL_API_H
#define PULSE_AROUSAL_API_H

#include <stdint.h>

#define PULSE_AROUSAL_API_VERSION 1u
#define PULSE_AROUSAL_API_EXPORT  "PulseArousal_GetExternalApi"

#if defined(_WIN32)
#define PA_API_CALL __cdecl
#else
#define PA_API_CALL
#endif

// Capabilities bits
#define PA_CAP_READ         (1ull << 0)
#define PA_CAP_WRITE        (1ull << 1)
#define PA_CAP_RELEASE      (1ull << 2)
#define PA_CAP_EVENTS       (1ull << 3)
#define PA_CAP_APPROACH     (1ull << 4)
#define PA_CAP_PERSISTENCE  (1ull << 5)

// Actor kinds
#define PA_ACTOR_ACTIVE_HERO  0
#define PA_ACTOR_HERO         1   // actor_id: 0 = Lucia, 1 = Jason
#define PA_ACTOR_NPC          2   // actor_id: EntityToActorId(entity.a, entity.b)

// Stages
#define PA_STAGE_CALM     0
#define PA_STAGE_WARM     1
#define PA_STAGE_AROUSED  2
#define PA_STAGE_HOT      3
#define PA_STAGE_PEAK     4

#ifdef __cplusplus
extern "C" {
#endif

typedef void (PA_API_CALL *PulseArousalEventFn)(const char* json, uint32_t length, void* user);

typedef struct PulseArousalExternalApi {
    uint32_t size;
    uint32_t version;

    uint32_t (PA_API_CALL *GetApiVersion)(void);
    uint64_t (PA_API_CALL *GetCapabilities)(void);
    int32_t  (PA_API_CALL *GetActiveHero)(void);

    float    (PA_API_CALL *GetArousal)(int32_t actorKind, uint64_t actorId);
    int32_t  (PA_API_CALL *GetStage)(int32_t actorKind, uint64_t actorId);
    float    (PA_API_CALL *GetLibido)(int32_t actorKind, uint64_t actorId);
    float    (PA_API_CALL *GetAfterglowMin)(int32_t actorKind, uint64_t actorId);
    int32_t  (PA_API_CALL *IsInAfterglow)(int32_t actorKind, uint64_t actorId);
    int32_t  (PA_API_CALL *IsAdrenalinePaused)(int32_t actorKind, uint64_t actorId);

    int32_t  (PA_API_CALL *GetActorStateJson)(int32_t actorKind, uint64_t actorId, char* buf, uint32_t cap);

    int32_t  (PA_API_CALL *SetArousal)(int32_t actorKind, uint64_t actorId, float value);
    int32_t  (PA_API_CALL *ModArousal)(int32_t actorKind, uint64_t actorId, float delta);
    int32_t  (PA_API_CALL *TriggerRelease)(int32_t actorKind, uint64_t actorId, float intensity, float enduranceMult);
    int32_t  (PA_API_CALL *SetAdrenaline)(int32_t actorKind, uint64_t actorId, int32_t active);
    int32_t  (PA_API_CALL *PinNpc)(uint64_t npcId, int32_t pin);

    float    (PA_API_CALL *EvaluateApproachChance)(uint64_t npcId);
    uint64_t (PA_API_CALL *EntityToActorId)(uint64_t entityA, uint64_t entityB);

    int32_t  (PA_API_CALL *SubscribeEvents)(PulseArousalEventFn callback, void* user);
    int32_t  (PA_API_CALL *UnsubscribeEvents)(int32_t subId);
} PulseArousalExternalApi;

#ifdef __cplusplus
}
#endif

#endif // PULSE_AROUSAL_API_H