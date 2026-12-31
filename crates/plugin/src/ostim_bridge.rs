use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use vicehook::{Entity, HMODULE};

pub const OSTIM_EXTERNAL_API_VERSION: u32 = 1;
pub const OSTIM_EXTERNAL_API_EXPORT: &[u8] = b"OStimGTA_GetExternalApi\0";

#[allow(dead_code)]
pub const OSTIM_CAP_READ_SCENES: u64 = 1 << 0;
#[allow(dead_code)]
pub const OSTIM_CAP_CATALOG: u64 = 1 << 1;
pub const OSTIM_CAP_EVENTS: u64 = 1 << 2;
pub const OSTIM_CAP_START: u64 = 1 << 3;
#[allow(dead_code)]
pub const OSTIM_CAP_STOP: u64 = 1 << 4;
#[allow(dead_code)]
pub const OSTIM_CAP_TRANSITION: u64 = 1 << 5;
#[allow(dead_code)]
pub const OSTIM_CAP_PAUSE: u64 = 1 << 6;
#[allow(dead_code)]
pub const OSTIM_CAP_START_BACKGROUND: u64 = 1 << 7;
#[allow(dead_code)]
pub const OSTIM_CAP_OBSERVERS: u64 = 1 << 8;
#[allow(dead_code)]
pub const OSTIM_CAP_ROOMS: u64 = 1 << 9;
#[allow(dead_code)]
pub const OSTIM_CAP_AFTERCARE: u64 = 1 << 10;
#[allow(dead_code)]
pub const OSTIM_CAP_ACTOR_STATES: u64 = 1 << 11;
#[allow(dead_code)]
pub const OSTIM_CAP_SCENE_ANCHOR: u64 = 1 << 12;

#[allow(dead_code)]
pub const OSTIM_STOP_IMMEDIATE: u32 = 0;
#[allow(dead_code)]
pub const OSTIM_STOP_AFTERCARE: u32 = 1;

pub type OStimSceneEventFn = Option<unsafe extern "C" fn(json: *const c_char, length: u32, user: *mut c_void)>;
type OStimGetExternalApiFn = unsafe extern "C" fn(wanted_version: u32) -> *const OStimExternalApi;

#[repr(C)]
pub struct OStimExternalApi {
    pub size: u32,
    pub version: u32,
    pub get_api_version: Option<unsafe extern "C" fn() -> u32>,
    pub get_capabilities: Option<unsafe extern "C" fn() -> u64>,
    pub get_framework_info: Option<unsafe extern "C" fn(*mut c_char, u32) -> i32>,
    pub get_scene_catalog: Option<unsafe extern "C" fn(*mut c_char, u32) -> i32>,
    pub get_active_scenes: Option<unsafe extern "C" fn(*mut c_char, u32) -> i32>,
    pub get_scene_state: Option<unsafe extern "C" fn(*const c_char, *mut c_char, u32) -> i32>,
    pub get_scene_participants: Option<unsafe extern "C" fn(*const c_char, *mut c_char, u32) -> i32>,
    pub get_available_transitions: Option<unsafe extern "C" fn(*const c_char, *mut c_char, u32) -> i32>,
    pub get_scene_observers: Option<unsafe extern "C" fn(*const c_char, *mut c_char, u32) -> i32>,
    pub validate_scene_request: Option<unsafe extern "C" fn(*const c_char) -> u64>,
    pub start_scene: Option<unsafe extern "C" fn(*const c_char) -> u64>,
    pub stop_scene: Option<unsafe extern "C" fn(*const c_char, u32) -> u64>,
    pub transition_scene: Option<unsafe extern "C" fn(*const c_char, *const c_char) -> u64>,
    pub pause_scene: Option<unsafe extern "C" fn(*const c_char) -> u64>,
    pub resume_scene: Option<unsafe extern "C" fn(*const c_char) -> u64>,
    pub subscribe_scene_events: Option<unsafe extern "C" fn(OStimSceneEventFn, *mut c_void) -> i32>,
    pub unsubscribe_scene_events: Option<unsafe extern "C" fn(OStimSceneEventFn, *mut c_void) -> i32>,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleA(lp_module_name: *const c_char) -> HMODULE;
    fn GetProcAddress(h_module: HMODULE, lp_proc_name: *const c_char) -> *mut c_void;
}

#[derive(Default)]
struct BridgeState {
    api_ptr: usize,
    module_ptr: usize,
    subscribed: bool,
    caps: u64,
}

static BRIDGE: OnceLock<Mutex<BridgeState>> = OnceLock::new();
static EVENT_QUEUE: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static SHUTDOWN_MODULE: AtomicUsize = AtomicUsize::new(0);
static LAST_CONN_FAIL_LOGGED: AtomicBool = AtomicBool::new(false);

fn bridge() -> &'static Mutex<BridgeState> {
    BRIDGE.get_or_init(|| Mutex::new(BridgeState::default()))
}

fn queue() -> &'static Mutex<VecDeque<String>> {
    EVENT_QUEUE.get_or_init(|| Mutex::new(VecDeque::with_capacity(64)))
}

unsafe extern "C" fn on_ostim_api_event(json: *const c_char, length: u32, _user: *mut c_void) {
    if json.is_null() {
        return;
    }
    let text = if length > 0 {
        let bytes = std::slice::from_raw_parts(json as *const u8, length as usize);
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        CStr::from_ptr(json).to_string_lossy().into_owned()
    };

    if text.contains("\"framework.shutdown\"") {
        if let Ok(mut st) = bridge().try_lock() {
            SHUTDOWN_MODULE.store(st.module_ptr, Ordering::Release);
            st.api_ptr = 0;
            st.subscribed = false;
            st.caps = 0;
        }
    }

    if let Ok(mut q) = queue().lock() {
        if q.len() >= 128 {
            q.pop_front();
        }
        q.push_back(text);
    }
}

pub fn is_connected() -> bool {
    bridge()
        .lock()
        .map(|st| st.api_ptr != 0)
        .unwrap_or(false)
}

pub fn capabilities() -> u64 {
    bridge().lock().map(|st| st.caps).unwrap_or(0)
}

pub fn can_start_background_scene() -> bool {
    bridge()
        .lock()
        .map(|st| st.api_ptr != 0 && (st.caps & OSTIM_CAP_START_BACKGROUND) != 0)
        .unwrap_or(false)
}

pub fn try_connect() -> Result<bool, String> {
    let mod_name = CString::new("OStimGTA.asi").unwrap();
    let hmod = unsafe { GetModuleHandleA(mod_name.as_ptr()) };
    if hmod.is_null() {
        return Ok(false);
    }
    let mod_addr = hmod as usize;
    if SHUTDOWN_MODULE.load(Ordering::Acquire) == mod_addr {
        return Ok(false);
    }

    {
        let st = bridge().lock().map_err(|_| "bridge lock failed".to_string())?;
        if st.api_ptr != 0 && st.module_ptr == mod_addr {
            return Ok(false);
        }
    }

    let proc_ptr = unsafe { GetProcAddress(hmod, OSTIM_EXTERNAL_API_EXPORT.as_ptr() as *const c_char) };
    if proc_ptr.is_null() {
        if !LAST_CONN_FAIL_LOGGED.swap(true, Ordering::Relaxed) {
            return Err("OStimGTA.asi найден, но без OStimGTA_GetExternalApi (старая версия?)".to_string());
        }
        return Ok(false);
    }

    let get_api: OStimGetExternalApiFn = unsafe { std::mem::transmute(proc_ptr) };
    let api_ptr = unsafe { get_api(OSTIM_EXTERNAL_API_VERSION) };
    if api_ptr.is_null() {
        return Ok(false);
    }

    let api = unsafe { &*api_ptr };
    if api.version != OSTIM_EXTERNAL_API_VERSION || (api.size as usize) < std::mem::size_of::<OStimExternalApi>() {
        return Err(format!("Несовместимая версия OStimGTA External API: v{} size={}", api.version, api.size));
    }

    let caps = api.get_capabilities.map(|f| unsafe { f() }).unwrap_or(0);
    let mut sub_ok = false;
    if (caps & OSTIM_CAP_EVENTS) != 0 {
        if let Some(sub) = api.subscribe_scene_events {
            sub_ok = unsafe { sub(Some(on_ostim_api_event), std::ptr::null_mut()) } != 0;
        }
    }

    let mut st = bridge().lock().map_err(|_| "bridge lock failed".to_string())?;
    st.api_ptr = api_ptr as usize;
    st.module_ptr = mod_addr;
    st.subscribed = sub_ok;
    st.caps = caps;
    LAST_CONN_FAIL_LOGGED.store(false, Ordering::Relaxed);
    Ok(true)
}

pub fn disconnect() {
    let (api_ptr, subscribed) = {
        let Ok(mut st) = bridge().lock() else {
            return;
        };
        let ptr = st.api_ptr;
        let sub = st.subscribed;
        st.api_ptr = 0;
        st.subscribed = false;
        st.caps = 0;
        (ptr, sub)
    };
    if api_ptr != 0 && subscribed {
        let api = unsafe { &*(api_ptr as *const OStimExternalApi) };
        if let Some(unsub) = api.unsubscribe_scene_events {
            unsafe { unsub(Some(on_ostim_api_event), std::ptr::null_mut()) };
        }
    }
}

fn read_json_with<F>(mut f: F) -> Option<String>
where
    F: FnMut(&OStimExternalApi, *mut c_char, u32) -> i32,
{
    let st = bridge().lock().ok()?;
    if st.api_ptr == 0 {
        return None;
    }
    let api = unsafe { &*(st.api_ptr as *const OStimExternalApi) };
    let needed = f(api, std::ptr::null_mut(), 0);
    if needed <= 0 {
        return None;
    }
    let cap = (needed as u32) + 1;
    let mut buf = vec![0u8; cap as usize];
    let got = f(api, buf.as_mut_ptr() as *mut c_char, cap);
    if got <= 0 {
        return None;
    }
    let actual = (got as usize).min(buf.len().saturating_sub(1));
    Some(String::from_utf8_lossy(&buf[..actual]).into_owned())
}

pub fn get_active_scenes_json() -> Option<String> {
    read_json_with(|api, buf, cap| match api.get_active_scenes {
        Some(f) => unsafe { f(buf, cap) },
        None => -1,
    })
}

pub fn get_scene_participants_json(scene_id: &str) -> Option<String> {
    let cs = CString::new(scene_id).ok()?;
    read_json_with(|api, buf, cap| match api.get_scene_participants {
        Some(f) => unsafe { f(cs.as_ptr(), buf, cap) },
        None => -1,
    })
}

pub fn start_scene_with_player(partner: Entity, animation: &str, origin: &str) -> Result<u64, &'static str> {
    let st = bridge().lock().map_err(|_| "bridge lock failed")?;
    if st.api_ptr == 0 {
        return Err("ostim_not_connected");
    }
    if (st.caps & OSTIM_CAP_START) == 0 {
        return Err("ostim_no_start_cap");
    }
    let api = unsafe { &*(st.api_ptr as *const OStimExternalApi) };
    let Some(start_fn) = api.start_scene else {
        return Err("ostim_no_start_fn");
    };
    let partner_hex = entity_to_hex32(partner);
    let anim_esc = escape_json_str(animation);
    let origin_esc = escape_json_str(origin);
    let req = format!(
        r#"{{"participants":["player","{}"],"animation":"{}","agreed":true,"origin":"{}"}}"#,
        partner_hex, anim_esc, origin_esc
    );
    let c_req = CString::new(req).map_err(|_| "bad_json_cstr")?;
    let cmd_id = unsafe { start_fn(c_req.as_ptr()) };
    if cmd_id == 0 {
        Err("ostim_refused_command")
    } else {
        Ok(cmd_id)
    }
}

pub fn start_background_scene(npc_a: Entity, npc_b: Entity, animation: &str, origin: &str) -> Result<u64, &'static str> {
    let st = bridge().lock().map_err(|_| "bridge lock failed")?;
    if st.api_ptr == 0 {
        return Err("ostim_not_connected");
    }
    if (st.caps & OSTIM_CAP_START_BACKGROUND) == 0 {
        return Err("ostim_no_background_cap");
    }
    let api = unsafe { &*(st.api_ptr as *const OStimExternalApi) };
    let Some(start_fn) = api.start_scene else {
        return Err("ostim_no_start_fn");
    };
    let a_hex = entity_to_hex32(npc_a);
    let b_hex = entity_to_hex32(npc_b);
    let anim_esc = escape_json_str(animation);
    let origin_esc = escape_json_str(origin);
    let req = format!(
        r#"{{"participants":["{}","{}"],"animation":"{}","agreed":true,"origin":"{}"}}"#,
        a_hex, b_hex, anim_esc, origin_esc
    );
    let c_req = CString::new(req).map_err(|_| "bad_json_cstr")?;
    let cmd_id = unsafe { start_fn(c_req.as_ptr()) };
    if cmd_id == 0 {
        Err("ostim_refused_command")
    } else {
        Ok(cmd_id)
    }
}

#[allow(dead_code)]
pub fn stop_scene(scene_id: &str, aftercare: bool) -> u64 {
    let Ok(st) = bridge().lock() else {
        return 0;
    };
    if st.api_ptr == 0 || (st.caps & OSTIM_CAP_STOP) == 0 {
        return 0;
    }
    let api = unsafe { &*(st.api_ptr as *const OStimExternalApi) };
    let Some(stop_fn) = api.stop_scene else {
        return 0;
    };
    let Ok(cs) = CString::new(scene_id) else {
        return 0;
    };
    let flags = if aftercare && (st.caps & OSTIM_CAP_AFTERCARE) != 0 {
        OSTIM_STOP_AFTERCARE
    } else {
        OSTIM_STOP_IMMEDIATE
    };
    unsafe { stop_fn(cs.as_ptr(), flags) }
}

pub fn entity_to_hex32(e: Entity) -> String {
    let (a, b) = (e.a, e.b); format!("{:016x}{:016x}", a, b)
}

pub fn hex32_to_entity(s: &str) -> Option<Entity> {
    let t = s.trim();
    if t.len() != 32 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let a = u64::from_str_radix(&t[..16], 16).ok()?;
    let b = u64::from_str_radix(&t[16..], 16).ok()?;
    Some(Entity { a, b })
}

pub fn drain_raw_events() -> Vec<String> {
    let Ok(mut q) = queue().lock() else {
        return Vec::new();
    };
    q.drain(..).collect()
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum OStimEvent {
    FrameworkReady,
    FrameworkShutdown,
    CommandCompleted {
        command_id: u64,
        op: String,
        ok: bool,
        scene_id: String,
        error_code: String,
    },
    SceneStarted {
        scene_id: String,
        origin: String,
        participants: Vec<Entity>,
    },
    SceneEnded {
        scene_id: String,
        origin: String,
    },
    ActorExcitementChanged {
        scene_id: String,
        entity: Option<Entity>,
        is_player: bool,
        excitement: f32,
        rising: bool,
    },
    ActorClimaxStarted {
        scene_id: String,
        entity: Option<Entity>,
        is_player: bool,
        count: u32,
    },
    ActorClimaxEnded {
        scene_id: String,
        entity: Option<Entity>,
        is_player: bool,
        count: u32,
    },
    ActorAfterglowStarted {
        scene_id: String,
        entity: Option<Entity>,
        is_player: bool,
    },
    ActorLeft {
        scene_id: String,
        entity: Option<Entity>,
        is_player: bool,
    },
}

pub fn parse_event(raw: &str) -> Option<OStimEvent> {
    let ev_name = json_str(raw, "event")?;
    match ev_name.as_str() {
        "framework.ready" => Some(OStimEvent::FrameworkReady),
        "framework.shutdown" => Some(OStimEvent::FrameworkShutdown),
        "command.completed" => {
            let command_id = json_u64(raw, "commandId").unwrap_or(0);
            let op = json_str(raw, "op").unwrap_or_default();
            let ok = json_bool(raw, "ok").unwrap_or(false);
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let error_code = if let Some(err_pos) = raw.find("\"error\"") {
                json_str(&raw[err_pos..], "code").unwrap_or_default()
            } else {
                String::new()
            };
            Some(OStimEvent::CommandCompleted {
                command_id,
                op,
                ok,
                scene_id,
                error_code,
            })
        }
        "scene.started" => {
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let origin = json_str(raw, "origin").unwrap_or_default();
            let participants = extract_hex32_entities(raw);
            Some(OStimEvent::SceneStarted {
                scene_id,
                origin,
                participants,
            })
        }
        "scene.ended" => {
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let origin = json_str(raw, "origin").unwrap_or_default();
            Some(OStimEvent::SceneEnded { scene_id, origin })
        }
        "actor.excitement_changed" => {
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let entity = json_str(raw, "entity").and_then(|s| hex32_to_entity(&s));
            let is_player = json_bool(raw, "isPlayer").unwrap_or(false);
            let excitement = json_f64(raw, "excitement").unwrap_or(0.0) as f32;
            let rising = json_bool(raw, "rising").unwrap_or(false);
            Some(OStimEvent::ActorExcitementChanged {
                scene_id,
                entity,
                is_player,
                excitement,
                rising,
            })
        }
        "actor.climax_started" => {
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let entity = json_str(raw, "entity").and_then(|s| hex32_to_entity(&s));
            let is_player = json_bool(raw, "isPlayer").unwrap_or(false);
            let count = json_u64(raw, "count").unwrap_or(1) as u32;
            Some(OStimEvent::ActorClimaxStarted {
                scene_id,
                entity,
                is_player,
                count,
            })
        }
        "actor.climax_ended" => {
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let entity = json_str(raw, "entity").and_then(|s| hex32_to_entity(&s));
            let is_player = json_bool(raw, "isPlayer").unwrap_or(false);
            let count = json_u64(raw, "count").unwrap_or(1) as u32;
            Some(OStimEvent::ActorClimaxEnded {
                scene_id,
                entity,
                is_player,
                count,
            })
        }
        "actor.afterglow_started" => {
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let entity = json_str(raw, "entity").and_then(|s| hex32_to_entity(&s));
            let is_player = json_bool(raw, "isPlayer").unwrap_or(false);
            Some(OStimEvent::ActorAfterglowStarted {
                scene_id,
                entity,
                is_player,
            })
        }
        "actor.left" => {
            let scene_id = json_str(raw, "sceneId").unwrap_or_default();
            let entity = json_str(raw, "entity").and_then(|s| hex32_to_entity(&s));
            let is_player = json_bool(raw, "isPlayer").unwrap_or(false);
            Some(OStimEvent::ActorLeft {
                scene_id,
                entity,
                is_player,
            })
        }
        _ => None,
    }
}

pub fn extract_hex32_entities(raw: &str) -> Vec<Entity> {
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i + 1;
            if start + 32 < bytes.len() && bytes[start + 32] == b'"' {
                if let Ok(slice) = std::str::from_utf8(&bytes[start..start + 32]) {
                    if let Some(ent) = hex32_to_entity(slice) {
                        if !out.contains(&ent) {
                            out.push(ent);
                        }
                        i = start + 33;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn find_json_value_start<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let mut search_from = 0;
    while let Some(rel) = json[search_from..].find(&pat) {
        let after_key = search_from + rel + pat.len();
        let rest = json[after_key..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            return Some(after_colon.trim_start());
        }
        search_from = after_key;
    }
    None
}

pub fn json_str(json: &str, key: &str) -> Option<String> {
    let val = find_json_value_start(json, key)?;
    let rest = val.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            return Some(out);
        }
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(ch);
        }
    }
    None
}

pub fn json_bool(json: &str, key: &str) -> Option<bool> {
    let val = find_json_value_start(json, key)?;
    if val.starts_with("true") {
        Some(true)
    } else if val.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

pub fn json_u64(json: &str, key: &str) -> Option<u64> {
    let val = find_json_value_start(json, key)?;
    let end = val
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(val.len());
    if end == 0 {
        return None;
    }
    val[..end].parse::<u64>().ok()
}

pub fn json_f64(json: &str, key: &str) -> Option<f64> {
    let val = find_json_value_start(json, key)?;
    let end = val
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(val.len());
    if end == 0 {
        return None;
    }
    val[..end].parse::<f64>().ok()
}