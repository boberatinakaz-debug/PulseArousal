use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use pulse_core::{ActorKey, ActorMeta, ArousalEngine, HeroId, Sex, WorldContext, ZoneKind};
use vicehook::{sys, Entity};

use crate::ostim_bridge::{hex32_to_entity, json_bool, json_f64, json_str, json_u64};

pub const PULSE_AROUSAL_API_VERSION: u32 = 1;

pub const PA_CAP_READ: u64 = 1 << 0;
pub const PA_CAP_WRITE: u64 = 1 << 1;
pub const PA_CAP_RELEASE: u64 = 1 << 2;
pub const PA_CAP_EVENTS: u64 = 1 << 3;
pub const PA_CAP_APPROACH: u64 = 1 << 4;
pub const PA_CAP_PERSISTENCE: u64 = 1 << 5;

pub const PA_ACTOR_ACTIVE_HERO: i32 = 0;
pub const PA_ACTOR_HERO: i32 = 1;
pub const PA_ACTOR_NPC: i32 = 2;

pub type PulseEventFn = Option<unsafe extern "C" fn(json: *const c_char, length: u32, user: *mut c_void)>;

#[repr(C)]
pub struct PulseArousalExternalApi {
    pub size: u32,
    pub version: u32,
    pub get_api_version: Option<unsafe extern "C" fn() -> u32>,
    pub get_capabilities: Option<unsafe extern "C" fn() -> u64>,
    pub get_active_hero: Option<unsafe extern "C" fn() -> i32>,
    pub get_arousal: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64) -> f32>,
    pub get_stage: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64) -> i32>,
    pub get_libido: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64) -> f32>,
    pub get_afterglow_min: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64) -> f32>,
    pub is_in_afterglow: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64) -> i32>,
    pub is_adrenaline_paused: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64) -> i32>,
    pub get_actor_state_json: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64, buf: *mut c_char, cap: u32) -> i32>,
    pub set_arousal: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64, value: f32) -> i32>,
    pub mod_arousal: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64, delta: f32) -> i32>,
    pub trigger_release: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64, intensity: f32, endurance_mult: f32) -> i32>,
    pub set_adrenaline: Option<unsafe extern "C" fn(actor_kind: i32, actor_id: u64, active: i32) -> i32>,
    pub pin_npc: Option<unsafe extern "C" fn(npc_id: u64, pin: i32) -> i32>,
    pub evaluate_approach_chance: Option<unsafe extern "C" fn(npc_id: u64) -> f32>,
    pub entity_to_actor_id: Option<unsafe extern "C" fn(a: u64, b: u64) -> u64>,
    pub subscribe_events: Option<unsafe extern "C" fn(cb: PulseEventFn, user: *mut c_void) -> i32>,
    pub unsubscribe_events: Option<unsafe extern "C" fn(sub_id: i32) -> i32>,
}

pub struct SharedCore {
    pub engine: ArousalEngine,
    pub active_hero: HeroId,
    pub last_zone: ZoneKind,
    pub now_game_min: f64,
    pub real_sec: f64,
    pub state_dirty: bool,
}

#[derive(Clone, Copy)]
struct SubEntry {
    id: i32,
    cb: unsafe extern "C" fn(*const c_char, u32, *mut c_void),
    user: usize,
}

static SHARED_CORE: OnceLock<Mutex<Option<SharedCore>>> = OnceLock::new();
static SUBSCRIBERS: OnceLock<Mutex<Vec<SubEntry>>> = OnceLock::new();
static NEXT_SUB_ID: AtomicI32 = AtomicI32::new(1);
static BUS_CMD_QUEUE: OnceLock<Mutex<VecDeque<(&'static str, String)>>> = OnceLock::new();

fn core_cell() -> &'static Mutex<Option<SharedCore>> {
    SHARED_CORE.get_or_init(|| Mutex::new(None))
}

fn subs_cell() -> &'static Mutex<Vec<SubEntry>> {
    SUBSCRIBERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn bus_queue() -> &'static Mutex<VecDeque<(&'static str, String)>> {
    BUS_CMD_QUEUE.get_or_init(|| Mutex::new(VecDeque::with_capacity(32)))
}

pub fn init_core(engine: ArousalEngine, active_hero: HeroId, now_game_min: f64) {
    if let Ok(mut g) = core_cell().lock() {
        *g = Some(SharedCore {
            engine,
            active_hero,
            last_zone: ZoneKind::Street,
            now_game_min,
            real_sec: 0.0,
            state_dirty: false,
        });
    }
}

pub fn shutdown_core() {
    if let Ok(mut g) = core_cell().lock() {
        *g = None;
    }
    if let Ok(mut s) = subs_cell().lock() {
        s.clear();
    }
}

pub fn with_core<R>(f: impl FnOnce(&SharedCore) -> R) -> Option<R> {
    let g: MutexGuard<'_, Option<SharedCore>> = core_cell().lock().ok()?;
    g.as_ref().map(f)
}

pub fn with_core_mut<R>(f: impl FnOnce(&mut SharedCore) -> R) -> Option<R> {
    let mut g: MutexGuard<'_, Option<SharedCore>> = core_cell().lock().ok()?;
    g.as_mut().map(f)
}

pub fn entity_key_u64(e: Entity) -> u64 {
    e.a ^ e.b.rotate_left(17)
}

fn resolve_actor_key(core: &SharedCore, actor_kind: i32, actor_id: u64) -> Option<ActorKey> {
    match actor_kind {
        PA_ACTOR_ACTIVE_HERO => Some(ActorKey::Hero(core.active_hero)),
        PA_ACTOR_HERO => match actor_id {
            0 => Some(ActorKey::Hero(HeroId::Lucia)),
            1 => Some(ActorKey::Hero(HeroId::Jason)),
            _ => None,
        },
        PA_ACTOR_NPC => Some(ActorKey::Npc(actor_id)),
        _ => None,
    }
}

pub fn actor_key_label(key: ActorKey) -> String {
    match key {
        ActorKey::Hero(HeroId::Lucia) => "hero:Lucia".to_string(),
        ActorKey::Hero(HeroId::Jason) => "hero:Jason".to_string(),
        ActorKey::Npc(id) => format!("npc:{id}"),
    }
}

pub fn format_actor_state_json(core: &SharedCore, key: ActorKey) -> Option<String> {
    let st = core.engine.get_state(key)?;
    let stage = st.stage();
    let stage_id = stage as i32;
    let sex_s = match st.meta.sex {
        Sex::Female => "female",
        Sex::Male => "male",
        Sex::Other => "other",
    };
    Some(format!(
        r#"{{"actor":"{}","eligible":{},"sex":"{}","arousal":{:.2},"stage":"{:?}","stageId":{},"libido":{:.2},"inAfterglow":{},"afterglowRemainingMin":{:.2},"afterglowTotalMin":{:.2},"adrenalinePaused":{},"sessionCount":{},"pinned":{}}}"#,
        actor_key_label(key),
        st.meta.is_eligible(),
        sex_s,
        st.arousal,
        stage,
        stage_id,
        st.libido,
        st.in_afterglow(),
        st.afterglow_remaining_min,
        st.afterglow_total_min,
        st.is_adrenaline_paused(),
        st.session_count,
        st.pinned
    ))
}

pub fn notify_c_subscribers(json: &str) {
    let list: Vec<SubEntry> = match subs_cell().lock() {
        Ok(g) => g.clone(),
        Err(_) => return,
    };
    if list.is_empty() {
        return;
    }
    let Ok(cstr) = CString::new(json) else {
        return;
    };
    let len = json.len() as u32;
    for entry in list {
        unsafe { (entry.cb)(cstr.as_ptr(), len, entry.user as *mut c_void) };
    }
}

pub fn parse_bus_actor(raw_actor: &str, active_hero: HeroId) -> Option<ActorKey> {
    let t = raw_actor.trim();
    if t.eq_ignore_ascii_case("hero") || t.eq_ignore_ascii_case("active") || t.eq_ignore_ascii_case("player") {
        return Some(ActorKey::Hero(active_hero));
    }
    if t.eq_ignore_ascii_case("lucia") || t.eq_ignore_ascii_case("hero:lucia") {
        return Some(ActorKey::Hero(HeroId::Lucia));
    }
    if t.eq_ignore_ascii_case("jason") || t.eq_ignore_ascii_case("hero:jason") {
        return Some(ActorKey::Hero(HeroId::Jason));
    }
    let rest = t.strip_prefix("npc:").unwrap_or(t);
    if let Some(ent) = hex32_to_entity(rest) {
        return Some(ActorKey::Npc(entity_key_u64(ent)));
    }
    if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16).ok().map(ActorKey::Npc);
    }
    rest.parse::<u64>().ok().map(ActorKey::Npc)
}

unsafe extern "C" fn on_bus_cmd(name: *const c_char, json: *const c_char, _ctx: *mut c_void) {
    if name.is_null() {
        return;
    }
    let n = CStr::from_ptr(name).to_string_lossy();
    let cmd: &'static str = match n.as_ref() {
        "pulse:cmd_set" => "set",
        "pulse:cmd_mod" => "mod",
        "pulse:cmd_release" => "release",
        "pulse:cmd_adrenaline" => "adrenaline",
        "pulse:cmd_pin" => "pin",
        "pulse:cmd_query" => "query",
        _ => return,
    };
    let payload = if json.is_null() {
        "{}".to_string()
    } else {
        CStr::from_ptr(json).to_string_lossy().into_owned()
    };
    if let Ok(mut q) = bus_queue().lock() {
        if q.len() >= 64 {
            q.pop_front();
        }
        q.push_back((cmd, payload));
    }
}

pub fn subscribe_bus_commands(module: vicehook::HMODULE) -> Vec<i32> {
    let cmds = [
        b"pulse:cmd_set\0".as_slice(),
        b"pulse:cmd_mod\0".as_slice(),
        b"pulse:cmd_release\0".as_slice(),
        b"pulse:cmd_adrenaline\0".as_slice(),
        b"pulse:cmd_pin\0".as_slice(),
        b"pulse:cmd_query\0".as_slice(),
    ];
    let mut ids = Vec::new();
    for c in cmds {
        let id = unsafe {
            sys::eventSubscribe(
                module,
                c.as_ptr() as *const c_char,
                on_bus_cmd as *mut c_void,
                std::ptr::null_mut(),
            )
        };
        if id > 0 {
            ids.push(id);
        }
    }
    ids
}

pub fn process_bus_commands() -> Vec<(String, String)> {
    let drained: Vec<(&'static str, String)> = match bus_queue().lock() {
        Ok(mut q) => q.drain(..).collect(),
        Err(_) => return Vec::new(),
    };
    if drained.is_empty() {
        return Vec::new();
    }

    let mut emits: Vec<(String, String)> = Vec::new();
    with_core_mut(|core| {
        let now_min = core.now_game_min;
        let real_sec = core.real_sec;
        let active_hero = core.active_hero;

        for (cmd, json) in drained {
            let actor_s = json_str(&json, "actor")
                .or_else(|| json_str(&json, "npc"))
                .unwrap_or_else(|| "hero".to_string());
            let Some(key) = parse_bus_actor(&actor_s, active_hero) else {
                continue;
            };

            match cmd {
                "set" => {
                    if let Some(val) = json_f64(&json, "value") {
                        if let ActorKey::Npc(id) = key {
                            if core.engine.get_state(key).is_none() {
                                let ctx = WorldContext {
                                    zone: core.last_zone,
                                    hour: 12.0,
                                    game_minutes: now_min,
                                    real_seconds: real_sec,
                                };
                                core.engine.ensure_npc(id, ActorMeta::adult_human(Sex::Other), &ctx);
                            }
                        }
                        core.engine.set(key, val as f32, real_sec);
                        core.state_dirty = true;
                    }
                }
                "mod" => {
                    if let Some(delta) = json_f64(&json, "delta") {
                        core.engine.mod_external(key, delta as f32, real_sec);
                        core.state_dirty = true;
                    }
                }
                "release" => {
                    let intensity = json_f64(&json, "intensity").unwrap_or(1.0) as f32;
                    let end = json_f64(&json, "endurance").unwrap_or(1.0) as f32;
                    if core.engine.trigger_release(key, intensity, end, now_min, real_sec).is_some() {
                        core.state_dirty = true;
                    }
                }
                "adrenaline" => {
                    let active = json_bool(&json, "active").unwrap_or(true);
                    core.engine.set_adrenaline(key, active);
                }
                "pin" => {
                    if let ActorKey::Npc(id) = key {
                        let pin = json_bool(&json, "pin").unwrap_or(true);
                        if pin {
                            core.engine.store.pin(id);
                        } else {
                            core.engine.store.unpin(id);
                        }
                    }
                }
                "query" => {
                    let req_id = json_u64(&json, "id").unwrap_or(0);
                    let body = format_actor_state_json(core, key).unwrap_or_else(|| {
                        format!(r#"{{"actor":"{}","found":false}}"#, actor_key_label(key))
                    });
                    let out = if let Some(inner) = body.strip_prefix('{') {
                        format!(r#"{{"id":{},"activeHero":"{:?}",{}"#, req_id, core.active_hero, inner)
                    } else {
                        body
                    };
                    emits.push(("pulse:query_result".to_string(), out));
                }
                _ => {}
            }
        }
    });

    for (ev, js) in &emits {
        if let (Ok(cn), Ok(cj)) = (CString::new(ev.as_str()), CString::new(js.as_str())) {
            unsafe { sys::eventEmit(cn.as_ptr(), cj.as_ptr()) };
        }
    }
    emits
}

unsafe extern "C" fn api_get_version() -> u32 {
    PULSE_AROUSAL_API_VERSION
}

unsafe extern "C" fn api_get_capabilities() -> u64 {
    PA_CAP_READ | PA_CAP_WRITE | PA_CAP_RELEASE | PA_CAP_EVENTS | PA_CAP_APPROACH | PA_CAP_PERSISTENCE
}

unsafe extern "C" fn api_get_active_hero() -> i32 {
    with_core(|c| match c.active_hero {
        HeroId::Lucia => 0,
        HeroId::Jason => 1,
    })
    .unwrap_or(-1)
}

unsafe extern "C" fn api_get_arousal(actor_kind: i32, actor_id: u64) -> f32 {
    with_core(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return -1.0;
        };
        c.engine.get_state(k).map(|s| s.arousal).unwrap_or(-1.0)
    })
    .unwrap_or(-1.0)
}

unsafe extern "C" fn api_get_stage(actor_kind: i32, actor_id: u64) -> i32 {
    with_core(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return -1;
        };
        c.engine.get_state(k).map(|s| s.stage() as i32).unwrap_or(-1)
    })
    .unwrap_or(-1)
}

unsafe extern "C" fn api_get_libido(actor_kind: i32, actor_id: u64) -> f32 {
    with_core(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return -1.0;
        };
        c.engine.get_state(k).map(|s| s.libido).unwrap_or(-1.0)
    })
    .unwrap_or(-1.0)
}

unsafe extern "C" fn api_get_afterglow_min(actor_kind: i32, actor_id: u64) -> f32 {
    with_core(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return -1.0;
        };
        c.engine.get_state(k).map(|s| s.afterglow_remaining_min).unwrap_or(-1.0)
    })
    .unwrap_or(-1.0)
}

unsafe extern "C" fn api_is_in_afterglow(actor_kind: i32, actor_id: u64) -> i32 {
    with_core(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return -1;
        };
        c.engine.get_state(k).map(|s| i32::from(s.in_afterglow())).unwrap_or(-1)
    })
    .unwrap_or(-1)
}

unsafe extern "C" fn api_is_adrenaline_paused(actor_kind: i32, actor_id: u64) -> i32 {
    with_core(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return -1;
        };
        c.engine.get_state(k).map(|s| i32::from(s.is_adrenaline_paused())).unwrap_or(-1)
    })
    .unwrap_or(-1)
}

unsafe extern "C" fn api_get_actor_state_json(actor_kind: i32, actor_id: u64, buf: *mut c_char, cap: u32) -> i32 {
    let Some(json) = with_core(|c| {
        let k = resolve_actor_key(c, actor_kind, actor_id)?;
        format_actor_state_json(c, k)
    })
    .flatten() else {
        return -2;
    };
    let bytes = json.as_bytes();
    let needed = bytes.len() as i32;
    if !buf.is_null() && cap > 0 {
        let copy_len = bytes.len().min((cap as usize).saturating_sub(1));
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, copy_len);
        *buf.add(copy_len) = 0;
    }
    needed
}

unsafe extern "C" fn api_set_arousal(actor_kind: i32, actor_id: u64, value: f32) -> i32 {
    with_core_mut(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return 0;
        };
        if c.engine.get_state(k).is_none() {
            return 0;
        }
        c.engine.set(k, value, c.real_sec);
        c.state_dirty = true;
        1
    })
    .unwrap_or(0)
}

unsafe extern "C" fn api_mod_arousal(actor_kind: i32, actor_id: u64, delta: f32) -> i32 {
    with_core_mut(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return 0;
        };
        if c.engine.get_state(k).is_none() {
            return 0;
        }
        c.engine.mod_external(k, delta, c.real_sec);
        c.state_dirty = true;
        1
    })
    .unwrap_or(0)
}

unsafe extern "C" fn api_trigger_release(actor_kind: i32, actor_id: u64, intensity: f32, endurance_mult: f32) -> i32 {
    with_core_mut(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return 0;
        };
        let end = if endurance_mult > 0.05 { endurance_mult } else { 1.0 };
        let ok = c
            .engine
            .trigger_release(k, intensity, end, c.now_game_min, c.real_sec)
            .is_some();
        if ok {
            c.state_dirty = true;
        }
        i32::from(ok)
    })
    .unwrap_or(0)
}

unsafe extern "C" fn api_set_adrenaline(actor_kind: i32, actor_id: u64, active: i32) -> i32 {
    with_core_mut(|c| {
        let Some(k) = resolve_actor_key(c, actor_kind, actor_id) else {
            return 0;
        };
        if c.engine.get_state(k).is_none() {
            return 0;
        }
        c.engine.set_adrenaline(k, active != 0);
        1
    })
    .unwrap_or(0)
}

unsafe extern "C" fn api_pin_npc(npc_id: u64, pin: i32) -> i32 {
    with_core_mut(|c| {
        let ok = if pin != 0 {
            c.engine.store.pin(npc_id)
        } else {
            c.engine.store.unpin(npc_id)
        };
        i32::from(ok)
    })
    .unwrap_or(0)
}

unsafe extern "C" fn api_evaluate_approach_chance(npc_id: u64) -> f32 {
    with_core(|c| {
        c.engine
            .evaluate_approach_chance(c.active_hero, ActorKey::Npc(npc_id), c.last_zone)
            .unwrap_or(-1.0)
    })
    .unwrap_or(-1.0)
}

unsafe extern "C" fn api_entity_to_actor_id(a: u64, b: u64) -> u64 {
    a ^ b.rotate_left(17)
}

unsafe extern "C" fn api_subscribe_events(cb: PulseEventFn, user: *mut c_void) -> i32 {
    let Some(func) = cb else {
        return 0;
    };
    let Ok(mut subs) = subs_cell().lock() else {
        return 0;
    };
    if subs.len() >= 16 {
        return 0;
    }
    let id = NEXT_SUB_ID.fetch_add(1, Ordering::Relaxed);
    subs.push(SubEntry {
        id,
        cb: func,
        user: user as usize,
    });
    id
}

unsafe extern "C" fn api_unsubscribe_events(sub_id: i32) -> i32 {
    let Ok(mut subs) = subs_cell().lock() else {
        return 0;
    };
    let before = subs.len();
    subs.retain(|s| s.id != sub_id);
    i32::from(subs.len() < before)
}

static API_TABLE: PulseArousalExternalApi = PulseArousalExternalApi {
    size: std::mem::size_of::<PulseArousalExternalApi>() as u32,
    version: PULSE_AROUSAL_API_VERSION,
    get_api_version: Some(api_get_version),
    get_capabilities: Some(api_get_capabilities),
    get_active_hero: Some(api_get_active_hero),
    get_arousal: Some(api_get_arousal),
    get_stage: Some(api_get_stage),
    get_libido: Some(api_get_libido),
    get_afterglow_min: Some(api_get_afterglow_min),
    is_in_afterglow: Some(api_is_in_afterglow),
    is_adrenaline_paused: Some(api_is_adrenaline_paused),
    get_actor_state_json: Some(api_get_actor_state_json),
    set_arousal: Some(api_set_arousal),
    mod_arousal: Some(api_mod_arousal),
    trigger_release: Some(api_trigger_release),
    set_adrenaline: Some(api_set_adrenaline),
    pin_npc: Some(api_pin_npc),
    evaluate_approach_chance: Some(api_evaluate_approach_chance),
    entity_to_actor_id: Some(api_entity_to_actor_id),
    subscribe_events: Some(api_subscribe_events),
    unsubscribe_events: Some(api_unsubscribe_events),
};

#[no_mangle]
pub unsafe extern "C" fn PulseArousal_GetExternalApi(wanted_version: u32) -> *const PulseArousalExternalApi {
    if wanted_version != PULSE_AROUSAL_API_VERSION {
        return std::ptr::null();
    }
    &API_TABLE
}