use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CStr, CString};
mod ostim_bridge;
mod persistence;
mod public_api;
mod ui;

use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};
use std::io::{Read, Seek, SeekFrom};
use std::time::Instant;

use ostim_bridge::OStimEvent;
use public_api::{with_core, with_core_mut};
use ui::{apply_menu_action, render_hud, render_menu, tab_item_count, MenuTab};
use pulse_core::{
    ActorKey, ActorMeta, AgeGroup, ArousalEngine, ArousalEvent, ClothingSlots, Config, DisplayMode, HeroId,
    IdleMode, Language, NpcObservation, Sex, Stage, WorldContext, ZoneKind,
};
use vicehook::{natives, sys, Entity, Vector3, BOOL, HMODULE};

const VK_ESCAPE: u32 = 0x1B;
const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_PRIOR: u32 = 0x21; // PgUp
const VK_NEXT: u32 = 0x22;  // PgDn
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_Q: u32 = 0x51;
const VK_E: u32 = 0x45;
const VK_A: u32 = 0x41;
const VK_D: u32 = 0x44;
const VK_K: u32 = 0x4B;
const VK_Y: u32 = 0x59;
const VK_N: u32 = 0x4E;
const VK_OEM_1: u8 = 0xBA;
const VH_BLOCK_KEYBOARD: u32 = 1;
const VH_BLOCK_PAD_NAV: u32 = 2;
const VH_BLOCK_MOUSE: u32 = 4;
const INPUT_PHONE: u32 = 0x4CF871D0;
const INPUT_CONTEXT_Y: u32 = 0xD51B784F; // Контекстная кнопка взаимодействия (не конфликтует с A/B/X)
const VH_STATE_BLOCK_HUD_MASK: u32 = 1u32 // LOADING
    | 2u32 // FADED_OUT
    | 4u32 // FADING
    | 8u32 // MAP
    | 16u32 // PAUSE_MENU
    | 32u32 // PAUSED
    | 64u32 // SWITCHING
    | 128u32 // CUTSCENE
    | 256u32 // DEAD
    | 512u32 // SHOP_MENU
    | 1024u32 // PHONE
    | 2048u32 // MENU
    | 0x8000_0000u32; // NOT_READY

const BONE_SKEL_HEAD: i32 = 0x5226; // SKEL_HEAD (21030) в GTA VI

pub(crate) const FEMALE_SPAWNS: &[(&str, &str)] = &[
    ("a_f_y_aa_sugarbaby_swim_mixed_high_00", "Sugarbaby Swim"),
    ("a_f_y_aa_localsexy_swim_athletic_mid_00", "Athletic Swim"),
    ("a_f_y_aa_localbeachpop_sexy_mixed_mid_00", "Beachpop Sexy"),
    ("s_f_y_aa_dancernine1nine_00", "Dancer 919"),
    ("s_f_y_aa_dancernine1ninecuban_00", "Dancer Cuban"),
    ("s_f_y_aa_bikinicarwash_00", "Bikini Carwash"),
];

pub(crate) const MALE_SPAWNS: &[(&str, &str)] = &[
    ("a_m_y_aa_localsexy_swim_athletic_mid_00", "Athletic Swim"),
    ("a_m_y_aa_touristsexy_swim_athletic_mid_00", "Tourist Swim"),
    ("a_m_y_aa_localbeachpop_sexy_mixed_mid_00", "Beachpop"),
    ("a_m_y_aa_nightclubpromoter_mixed_mixed_mid_00", "Club Promoter"),
];

pub(crate) fn wrap_idx(cur: usize, len: usize, dir: f32) -> usize {
    if dir < 0.0 { (cur + len - 1) % len } else { (cur + 1) % len }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VhWornPiece {
    item: u32,
    category: u32,
}

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
extern "system" {
    fn keybd_event(b_vk: u8, b_scan: u8, dw_flags: u32, dw_extra_info: usize);
    fn FindWindowA(lp_class_name: *const c_char, lp_window_name: *const c_char) -> *mut c_void;
    fn GetClientRect(h_wnd: *mut c_void, lp_rect: *mut Rect) -> BOOL;
}

fn tap_ostim_start() {
    // VK_OEM_1 (';' / 'Ж'), аппаратный сканкод 0x27 — fallback-ключ запуска 2P из OStimGTA.ini
    unsafe {
        keybd_event(VK_OEM_1, 0x27, 0, 0);
        sys::scriptWait(45);
        keybd_event(VK_OEM_1, 0x27, 2, 0);
    }
}

pub(crate) fn ostim_in_scene(rt: &Runtime) -> bool {
    rt.ostim_scene_active || rt.ostim_scene_start_sec.is_some()
}

fn start_ostim_scene(rt: &mut Runtime, partner_ent: Entity, clock: &str) {
    if rt.ostim_api_connected {
        match ostim_bridge::start_scene_with_player(partner_ent, "", "pulse_arousal") {
            Ok(cmd_id) => {
                rt.ostim_pending_cmd_id = cmd_id;
                push_log(rt, clock, format!("OStimGTA API: запрос StartScene (#{cmd_id})"));
                return;
            }
            Err(err) => {
                push_log(rt, clock, format!("OStimGTA API StartScene err ({err}) -> fallback ';'"));
            }
        }
    }
    tap_ostim_start();
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleFileNameA(h_module: HMODULE, lp_filename: *mut c_char, n_size: u32) -> u32;
    fn GetModuleHandleA(lp_module_name: *const c_char) -> HMODULE;
    fn GetProcAddress(h_module: HMODULE, lp_proc_name: *const c_char) -> *mut c_void;
}

type WorldToScreenFn = unsafe extern "C" fn(*const Vector3, *mut f32, *mut f32) -> BOOL;
type WorldGetNearFn = unsafe extern "C" fn(i32, *const Vector3, f32, *mut Entity, i32) -> i32;

fn get_vh_proc(name: &str) -> *mut c_void {
    let h = unsafe { GetModuleHandleA(cstr("ViceHook.dll").as_ptr()) };
    if h.is_null() {
        return std::ptr::null_mut();
    }
    unsafe { GetProcAddress(h, cstr(name).as_ptr()) }
}

fn try_world_get_near(pos: &Vector3, radius: f32, out: &mut [Entity]) -> Option<i32> {
    static WGN: OnceLock<Option<WorldGetNearFn>> = OnceLock::new();
    let f = *WGN.get_or_init(|| {
        let p = get_vh_proc("worldGetNear");
        if p.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute::<*mut c_void, WorldGetNearFn>(p) })
        }
    });
    f.map(|func| unsafe { func(0, pos, radius, out.as_mut_ptr(), out.len() as i32) })
}

fn game_aspect_ratio() -> f32 {
    let cls = cstr("sgaWindowClass");
    let hwnd = unsafe { FindWindowA(cls.as_ptr(), std::ptr::null()) };
    if !hwnd.is_null() {
        let mut r = Rect::default();
        if unsafe { GetClientRect(hwnd, &mut r) } != 0 {
            let w = (r.right - r.left) as f32;
            let h = (r.bottom - r.top) as f32;
            if w > 100.0 && h > 100.0 {
                return w / h;
            }
        }
    }
    16.0 / 9.0
}

#[derive(Clone, Copy)]
struct CamBasis {
    at: Vector3,
    rx: f32,
    ry: f32,
    ux: f32,
    uy: f32,
    uz: f32,
    fx: f32,
    fy: f32,
    fz: f32,
    sx: f32,
    sy: f32,
}

pub(crate) fn read_cam_basis() -> Option<CamBasis> {
    let fov = natives::CAM::GET_GAMEPLAY_CAM_FOV();
    if !(fov.is_finite() && fov > 1.0 && fov < 179.0) {
        return None;
    }
    let at = natives::CAM::GET_GAMEPLAY_CAM_COORD();
    let turn = natives::CAM::GET_GAMEPLAY_CAM_ROT(2);
    let (p, y) = if turn.x.abs() > 6.5 || turn.z.abs() > 6.5 {
        (turn.x.to_radians(), turn.z.to_radians())
    } else {
        (turn.x, turn.z)
    };
    let (sp, cp) = p.sin_cos();
    let (sy, cy) = y.sin_cos();
    let t = 2.0 * (fov.to_radians() * 0.5).tan();
    let aspect = game_aspect_ratio();
    Some(CamBasis {
        at,
        rx: cy,
        ry: sy,
        ux: sy * sp,
        uy: -cy * sp,
        uz: cp,
        fx: -sy * cp,
        fy: cy * cp,
        fz: sp,
        sx: t * aspect,
        sy: t,
    })
}

fn project_with_cam(cam: &CamBasis, pos: &Vector3) -> Option<(f32, f32)> {
    let dx = pos.x - cam.at.x;
    let dy = pos.y - cam.at.y;
    let dz = pos.z - cam.at.z;
    let r = dx * cam.rx + dy * cam.ry;
    let u = dx * cam.ux + dy * cam.uy + dz * cam.uz;
    let d = dx * cam.fx + dy * cam.fy + dz * cam.fz;
    if !(r.is_finite() && u.is_finite() && d.is_finite()) || d < 0.1 {
        return None;
    }
    let x = 0.5 + r / (d * cam.sx);
    let y = 0.5 - u / (d * cam.sy);
    if x.is_finite() && y.is_finite() {
        Some((x, y))
    } else {
        None
    }
}

pub(crate) fn try_world_to_screen(at: &Vector3, cam: Option<&CamBasis>, sx: &mut f32, sy: &mut f32) -> (bool, &'static str) {
    static W2S: OnceLock<Option<WorldToScreenFn>> = OnceLock::new();
    let f = *W2S.get_or_init(|| {
        let p = get_vh_proc("worldToScreen");
        if p.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute::<*mut c_void, WorldToScreenFn>(p) })
        }
    });
    if let Some(func) = f {
        let (mut tx, mut ty) = (-1.0_f32, -1.0_f32);
        if unsafe { func(at, &mut tx, &mut ty) } != 0
            && tx.is_finite()
            && ty.is_finite()
            && tx >= -0.05
            && tx <= 1.05
            && ty >= -0.05
            && ty <= 1.05
        {
            *sx = tx;
            *sy = ty;
            return (true, "VH");
        }
    }
    if let Some(c) = cam {
        if let Some((cx, cy)) = project_with_cam(c, at) {
            *sx = cx;
            *sy = cy;
            return (true, "Cam");
        }
    }
    (false, "-")
}

static MODULE_PTR: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static KEY_QUEUE: OnceLock<Mutex<VecDeque<u32>>> = OnceLock::new();
pub(crate) static CLEANUP_STATE: OnceLock<Mutex<CleanupHandles>> = OnceLock::new();
static OSTIM_RELEASE_PENDING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct CleanupHandles {
    claim_id: i32,
    owner_id: i32,
    ostim_sub_id: i32,
    ostim_sub_id2: i32,
    bus_sub_ids: Vec<i32>,
    state_path: String,
    heart_tex: i32,
    last_stamina_ped: Entity,
    stamina_modified: bool,
    active_approach_ped: Entity,
    active_flirt_peds: [Entity; 2],
    vanilla_prompt_handle: i32,
}

#[derive(Clone)]
pub(crate) struct FocusNpcInfo {
    pub(crate) key: Option<ActorKey>,
    pub(crate) entity: Entity,
    pub(crate) sex: Sex,
    pub(crate) distance: f32,
    pub(crate) worn_count: usize,
    pub(crate) worn_samples: Vec<(u32, u32)>,
}

impl Default for FocusNpcInfo {
    fn default() -> Self {
        Self {
            key: None,
            entity: Entity::default(),
            sex: Sex::Other,
            distance: 0.0,
            worn_count: 0,
            worn_samples: Vec::new(),
        }
    }
}

pub(crate) struct Runtime {
    pub(crate) active_hero: HeroId,
    pub(crate) menu_open: bool,
    pub(crate) tab: MenuTab,
    pub(crate) cursor: usize,
    pub(crate) ui_hero_edit: HeroId,
    pub(crate) settings_cat: usize,
    pub(crate) debug_rel_idx: usize,
    pub(crate) debug_time_idx: usize,
    pub(crate) log_scroll: usize,
    pub(crate) waiting_rebind_target: u8, // 0=нет, 1=menu_vk, 2=approach_vk
    pub(crate) manual_zone: Option<ZoneKind>,
    pub(crate) last_zone: ZoneKind,
    pub(crate) last_ped_count: i32,
    pub(crate) focus_npc: FocusNpcInfo,
    pub(crate) time_offset_min: f64,
    pub(crate) events_log: VecDeque<String>,
    pub(crate) ini_path: String,
    claim_id: i32,
    owner_id: i32,
    pub(crate) last_scan_sec: f64,
    nearby_cache: Vec<NpcObservation>,
    start_instant: Instant,
    last_frame_sec: f64,
    last_event_emit_sec: f64,
    pub(crate) is_drunk: bool,
    drunk_level: f32,
    last_partner_call_min: f64,
    last_head_look_sec: f64,
    head_look_active: bool,
    pub(crate) spawn_f_idx: usize,
    pub(crate) spawn_m_idx: usize,
    pub(crate) spawn_aroused_male: bool,
    heart_tex: i32,
    heart_last_pct: i32,
    heart_last_state: u32,
    heart_buf: Vec<u32>,
    vh_log_offset: u64,
    last_ostim_rel_sec: f64,
    ostim_scene_start_sec: Option<f64>,
    ostim_partner_key: Option<ActorKey>,
    vh_log_path: String,
    pub(crate) last_mutual_check_sec: f64,
    pub(crate) spark_npc_key: Option<ActorKey>,
    pub(crate) spark_npc_entity: Option<Entity>,
    pub(crate) spark_npc_sex: Sex,
    pub(crate) spark_until_sec: f64,
    spark_last_turn_sec: f64,
    pub(crate) spark_is_initiative: bool,
    pub(crate) approaching_npc: Option<ApproachingNpc>,
    last_initiative_scan_sec: f64,
    initiative_cooldowns: HashMap<ActorKey, f64>,
    pub(crate) approach_candidates: Vec<(Entity, ActorKey, Sex)>,
    flirt_candidates: Vec<(Entity, ActorKey, Sex)>,
    pub(crate) npc_flirt: Option<NpcFlirt>,
    last_flirt_scan_sec: f64,
    flirt_cooldowns: HashMap<ActorKey, f64>,
    pub(crate) overhead_entities: Vec<(Entity, ActorKey, Sex, AgeGroup)>,
    pub(crate) w2s_total: usize,
    pub(crate) w2s_shown: usize,
    pub(crate) w2s_sample: (f32, f32),
    pub(crate) w2s_mode: &'static str,
    pub(crate) approach_cooldowns: HashMap<ActorKey, f64>,
    pub(crate) last_approach_msg: Option<(String, bool, f64)>,
    pub(crate) held_npc: Option<HeldNpc>,
    state_path: String,
    last_state_save_sec: f64,
    last_ostim_probe_sec: f64,
    pub(crate) ostim_api_connected: bool,
    pub(crate) ostim_scene_active: bool,
    ostim_scene_id: Option<String>,
    ostim_pending_cmd_id: u64,
    ostim_participants: Vec<ActorKey>,
    ostim_climax_times: HashMap<ActorKey, f64>,
    ostim_any_climax_in_scene: bool,
    ostim_hero_climaxes: u32,
    pending_auto_exit_at: Option<f64>,
    pending_ostim_start: Option<Entity>,
    pub(crate) last_stamina_mult: f32,
    last_stamina_ped: Entity,
    vanilla_prompt_handle: i32,
    vanilla_prompt_label: String,
    vanilla_prompt_target: Option<(Entity, ActorKey, Sex)>,
}

pub(crate) struct HeldNpc {
    entity: Entity,
    started_sec: f64,
    last_refresh_sec: f64,
    scene_started: bool,
}

pub(crate) struct ApproachingNpc {
    pub(crate) key: ActorKey,
    pub(crate) entity: Entity,
    pub(crate) sex: Sex,
    started_sec: f64,
    last_task_sec: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NpcFlirtPhase {
    Approaching,
    Flirting,
}

pub(crate) struct NpcFlirt {
    pub(crate) key_a: ActorKey,
    ent_a: Entity,
    sex_a: Sex,
    pub(crate) key_b: ActorKey,
    ent_b: Entity,
    sex_b: Sex,
    pub(crate) phase: NpcFlirtPhase,
    started_sec: f64,
    phase_started_sec: f64,
    flirt_duration_sec: f64,
    last_task_sec: f64,
    last_aura_sec: f64,
}

fn cstr(s: &str) -> CString {
    if s.as_bytes().contains(&0) {
        CString::new(s.replace('\0', "")).unwrap()
    } else {
        CString::new(s).unwrap()
    }
}

fn log_line(msg: &str) {
    let c = cstr(&format!("[Pulse] {msg}"));
    unsafe { sys::logLine(c.as_ptr()) };
}

pub(crate) fn notify(msg: &str) {
    let c = cstr(&format!("Pulse: {msg}"));
    unsafe { sys::showNotification(c.as_ptr()) };
}

fn emit_event(name: &str, json: &str) {
    let cn = cstr(name);
    let cj = cstr(json);
    unsafe { sys::eventEmit(cn.as_ptr(), cj.as_ptr()) };
}

pub(crate) fn key_name(vk: u32) -> String {
    let mut buf = [0u8; 64];
    let n = unsafe { sys::keyToText(vk, buf.as_mut_ptr() as *mut c_char, buf.len() as i32) };
    if n > 0 {
        let s = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }
            .to_string_lossy()
            .trim()
            .to_string();
        if !s.is_empty() {
            return s;
        }
    }
    format!("VK 0x{vk:02X}")
}

fn resolve_ini_path() -> String {
    let mut buf = [0u8; 512];
    let m = MODULE_PTR.load(Ordering::Relaxed);
    let len = unsafe { GetModuleFileNameA(m, buf.as_mut_ptr() as *mut c_char, buf.len() as u32) };
    if len > 0 {
        let full = String::from_utf8_lossy(&buf[..len as usize]).into_owned();
        if let Some(pos) = full.rfind(['\\', '/']) {
            return format!("{}\\PulseArousal.ini", &full[..pos]);
        }
    }
    "mods\\PulseArousal.ini".to_string()
}

fn ini_get(path: &str, section: &str, key: &str, def: &str) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return def.to_string();
    };
    let mut cur_sec = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            cur_sec = s.trim().to_string();
            continue;
        }
        if cur_sec.eq_ignore_ascii_case(section) {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return v.trim().to_string();
                }
            }
        }
    }
    def.to_string()
}

fn ini_set(path: &str, section: &str, key: &str, val: &str) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let mut cur_sec = String::new();
    let mut sec_insert_at: Option<usize> = None;
    let mut updated = false;

    for i in 0..lines.len() {
        let t = lines[i].trim();
        if t.starts_with('[') && t.ends_with(']') {
            if cur_sec.eq_ignore_ascii_case(section) && !updated {
                sec_insert_at = Some(i);
            }
            cur_sec = t[1..t.len() - 1].trim().to_string();
            continue;
        }
        if cur_sec.eq_ignore_ascii_case(section) {
            if let Some((k, _)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    lines[i] = format!("{key}={val}");
                    updated = true;
                    break;
                }
            }
        }
    }

    if !updated {
        if let Some(pos) = sec_insert_at {
            lines.insert(pos, format!("{key}={val}"));
        } else if cur_sec.eq_ignore_ascii_case(section) {
            lines.push(format!("{key}={val}"));
        } else {
            if !lines.is_empty() && !lines.last().unwrap().is_empty() {
                lines.push(String::new());
            }
            lines.push(format!("[{section}]"));
            lines.push(format!("{key}={val}"));
        }
    }

    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

fn load_config(path: &str) -> Config {
    let legacy = path
        .rfind(['\\', '/'])
        .map(|pos| format!("{}\\ViceArousal.ini", &path[..pos]));
    let effective = if std::path::Path::new(path).exists() {
        path
    } else if let Some(ref lp) = legacy {
        if std::path::Path::new(lp).exists() {
            lp.as_str()
        } else {
            path
        }
    } else {
        path
    };
    let path = effective;
    let mut cfg = Config::default();
    let vk_s = ini_get(path, "Keys", "menu_vk", "0xDD");
    let parsed_vk = if let Some(hex) = vk_s.strip_prefix("0x").or_else(|| vk_s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        vk_s.parse::<u32>().ok()
    };
    if let Some(vk) = parsed_vk {
        if (1..=254).contains(&vk) {
            cfg.menu_vk = vk;
        }
    }

    cfg.idle_mode = match ini_get(path, "Gameplay", "idle_mode", "slow_grow").as_str() {
        "freeze" => IdleMode::Freeze,
        _ => IdleMode::SlowGrow,
    };
    cfg.hero_hud_mode = parse_display(&ini_get(path, "HUD", "hero_mode", "dynamic"));
    cfg.npc_hud_mode = parse_display(&ini_get(path, "HUD", "npc_mode", "dynamic"));

    if let Ok(v) = ini_get(path, "Gameplay", "base_grow_per_hour", "2.4").parse::<f32>() {
        cfg.base_grow_per_game_hour = v.clamp(0.0, 60.0);
    }
    if let Ok(v) = ini_get(path, "Gameplay", "base_afterglow_min", "90").parse::<f32>() {
        cfg.base_afterglow_min = v.clamp(5.0, 360.0);
    }
    if let Ok(v) = ini_get(path, "Gameplay", "adrenaline_tail_sec", "8").parse::<f32>() {
        cfg.adrenaline_tail_sec = v.clamp(0.0, 60.0);
    }
    if let Ok(v) = ini_get(path, "Gameplay", "npc_rare_peak_chance", "0.03").parse::<f32>() {
        cfg.npc_rare_peak_chance = v.clamp(0.0, 1.0);
    }
    if let Ok(v) = ini_get(path, "PartnerCalls", "enabled", "true").parse::<bool>() {
        cfg.partner_calls_enabled = v;
    }
    if let Ok(v) = ini_get(path, "Gameplay", "mutual_enabled", "true").parse::<bool>() {
        cfg.mutual_enabled = v;
    }
    if let Ok(v) = ini_get(path, "Gameplay", "mutual_chance", "0.25").parse::<f32>() {
        cfg.mutual_chance = v.clamp(0.0, 1.0);
    }
    if let Ok(v) = ini_get(path, "HUD", "npc_overhead_debug", "true").parse::<bool>() {
        cfg.npc_overhead_debug = v;
    }
    if let Ok(v) = ini_get(path, "Gameplay", "high_arousal_taper_enabled", "true").parse::<bool>() {
        cfg.high_arousal_taper_enabled = v;
    }
    if let Ok(v) = ini_get(path, "Gameplay", "hard_peak_requires_stimulus", "true").parse::<bool>() {
        cfg.hard_peak_requires_stimulus = v;
    }
    if let Ok(v) = ini_get(path, "HUD", "peak_fx_enabled", "true").parse::<bool>() {
        cfg.peak_fx_enabled = v;
    }
    if let Ok(v) = ini_get(path, "Gameplay", "npc_initiative_enabled", "true").parse::<bool>() {
        cfg.npc_initiative_enabled = v;
    }
    if let Ok(v) = ini_get(path, "Gameplay", "npc_initiative_min_arousal", "88").parse::<f32>() {
        cfg.npc_initiative_min_arousal = v.clamp(50.0, 100.0);
    }
    if let Ok(v) = ini_get(path, "Gameplay", "npc_flirt_enabled", "true").parse::<bool>() {
        cfg.npc_flirt_enabled = v;
    }
    if let Ok(v) = ini_get(path, "HUD", "hero_show_percent", "true").parse::<bool>() {
        cfg.hero_hud_show_percent = v;
    }
    if let Ok(v) = ini_get(path, "Gameplay", "auto_exit_scene_on_limit", "true").parse::<bool>() {
        cfg.auto_exit_scene_on_limit = v;
    }
    cfg.language = match ini_get(path, "General", "language", "ru")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "en" | "english" => Language::En,
        _ => Language::Ru,
    };
    let app_vk_s = ini_get(path, "Keys", "approach_vk", "0x4A");
    let parsed_app_vk = if let Some(hex) = app_vk_s.strip_prefix("0x").or_else(|| app_vk_s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        app_vk_s.parse::<u32>().ok()
    };
    if let Some(vk) = parsed_app_vk {
        if (1..=254).contains(&vk) {
            cfg.approach_vk = vk;
        }
    }
    if let Ok(v) = ini_get(path, "PartnerCalls", "cooldown_hours", "12.0").parse::<f32>() {
        cfg.partner_call_cooldown_hours = v.clamp(1.0, 72.0);
    }

    for (sec, prof) in [("Lucia", &mut cfg.lucia), ("Jason", &mut cfg.jason)] {
        if let Ok(v) = ini_get(path, sec, "endurance_mult", "1.0").parse::<f32>() {
            prof.endurance_mult = v.clamp(0.3, 2.5);
        }
        if let Ok(v) = ini_get(path, sec, "initial_libido", &prof.initial_libido.to_string()).parse::<f32>() {
            prof.initial_libido = v.clamp(0.0, 100.0);
        }
        if let Ok(v) = ini_get(path, sec, "nearby_male_weight", &prof.nearby_male_weight.to_string()).parse::<f32>() {
            prof.nearby_male_weight = v.clamp(0.0, 3.0);
        }
        if let Ok(v) = ini_get(path, sec, "nearby_female_weight", &prof.nearby_female_weight.to_string()).parse::<f32>() {
            prof.nearby_female_weight = v.clamp(0.0, 3.0);
        }
        if let Ok(v) = ini_get(path, sec, "libido_grow_per_day", "4.0").parse::<f32>() {
            prof.libido_grow_per_day = v.clamp(0.0, 30.0);
        }
        if let Ok(v) = ini_get(path, sec, "libido_dip_per_release", "2.5").parse::<f32>() {
            prof.libido_dip_per_release = v.clamp(0.0, 20.0);
        }
    }
    cfg
}

pub(crate) fn save_config(path: &str, cfg: &Config) {
    ini_set(path, "Keys", "menu_vk", &format!("0x{:02X}", cfg.menu_vk));
    ini_set(path, "Keys", "approach_vk", &format!("0x{:02X}", cfg.approach_vk));
    ini_set(
        path,
        "Gameplay",
        "idle_mode",
        match cfg.idle_mode {
            IdleMode::SlowGrow => "slow_grow",
            IdleMode::Freeze => "freeze",
        },
    );
    ini_set(path, "HUD", "hero_mode", display_to_str(cfg.hero_hud_mode));
    ini_set(path, "HUD", "npc_mode", display_to_str(cfg.npc_hud_mode));
    ini_set(path, "Gameplay", "base_grow_per_hour", &format!("{:.1}", cfg.base_grow_per_game_hour));
    ini_set(path, "Gameplay", "base_afterglow_min", &format!("{:.0}", cfg.base_afterglow_min));
    ini_set(path, "Gameplay", "adrenaline_tail_sec", &format!("{:.0}", cfg.adrenaline_tail_sec));
    ini_set(path, "Gameplay", "npc_rare_peak_chance", &format!("{:.2}", cfg.npc_rare_peak_chance));
    ini_set(path, "PartnerCalls", "enabled", &cfg.partner_calls_enabled.to_string());
    ini_set(path, "PartnerCalls", "cooldown_hours", &format!("{:.1}", cfg.partner_call_cooldown_hours));
    ini_set(path, "Gameplay", "mutual_enabled", &cfg.mutual_enabled.to_string());
    ini_set(path, "Gameplay", "mutual_chance", &format!("{:.2}", cfg.mutual_chance));
    ini_set(path, "Gameplay", "high_arousal_taper_enabled", &cfg.high_arousal_taper_enabled.to_string());
    ini_set(path, "Gameplay", "hard_peak_requires_stimulus", &cfg.hard_peak_requires_stimulus.to_string());
    ini_set(path, "HUD", "npc_overhead_debug", &cfg.npc_overhead_debug.to_string());
    ini_set(path, "HUD", "peak_fx_enabled", &cfg.peak_fx_enabled.to_string());
    ini_set(path, "Gameplay", "npc_initiative_enabled", &cfg.npc_initiative_enabled.to_string());
    ini_set(path, "Gameplay", "npc_initiative_min_arousal", &format!("{:.0}", cfg.npc_initiative_min_arousal));
    ini_set(path, "Gameplay", "npc_flirt_enabled", &cfg.npc_flirt_enabled.to_string());
    ini_set(path, "HUD", "hero_show_percent", &cfg.hero_hud_show_percent.to_string());
    ini_set(path, "Gameplay", "auto_exit_scene_on_limit", &cfg.auto_exit_scene_on_limit.to_string());
    ini_set(
        path,
        "General",
        "language",
        match cfg.language {
            Language::Ru => "ru",
            Language::En => "en",
        },
    );

    for (sec, prof) in [("Lucia", &cfg.lucia), ("Jason", &cfg.jason)] {
        ini_set(path, sec, "endurance_mult", &format!("{:.2}", prof.endurance_mult));
        ini_set(path, sec, "initial_libido", &format!("{:.0}", prof.initial_libido));
        ini_set(path, sec, "nearby_male_weight", &format!("{:.2}", prof.nearby_male_weight));
        ini_set(path, sec, "nearby_female_weight", &format!("{:.2}", prof.nearby_female_weight));
        ini_set(path, sec, "libido_grow_per_day", &format!("{:.1}", prof.libido_grow_per_day));
        ini_set(path, sec, "libido_dip_per_release", &format!("{:.1}", prof.libido_dip_per_release));
    }
}

fn parse_display(s: &str) -> DisplayMode {
    match s {
        "always" => DisplayMode::Always,
        "off" => DisplayMode::Off,
        _ => DisplayMode::Dynamic,
    }
}

fn display_to_str(m: DisplayMode) -> &'static str {
    match m {
        DisplayMode::Always => "always",
        DisplayMode::Off => "off",
        DisplayMode::Dynamic => "dynamic",
    }
}

pub(crate) fn current_lang() -> Language {
    with_core(|c| c.engine.config.language).unwrap_or(Language::Ru)
}

pub(crate) fn display_label(m: DisplayMode, lang: Language) -> &'static str {
    match (m, lang) {
        (DisplayMode::Always, Language::Ru) => "Всегда вкл",
        (DisplayMode::Always, Language::En) => "Always On",
        (DisplayMode::Off, Language::Ru) => "Выкл",
        (DisplayMode::Off, Language::En) => "Off",
        (DisplayMode::Dynamic, Language::Ru) => "Динамический",
        (DisplayMode::Dynamic, Language::En) => "Dynamic",
    }
}

pub(crate) fn cycle_display(m: DisplayMode) -> DisplayMode {
    match m {
        DisplayMode::Dynamic => DisplayMode::Always,
        DisplayMode::Always => DisplayMode::Off,
        DisplayMode::Off => DisplayMode::Dynamic,
    }
}

pub(crate) fn zone_label_opt(z: Option<ZoneKind>, lang: Language) -> &'static str {
    match z {
        None => match lang {
            Language::Ru => "Авто",
            Language::En => "Auto",
        },
        Some(k) => k.label(lang),
    }
}

pub(crate) fn cycle_zone_opt(z: Option<ZoneKind>) -> Option<ZoneKind> {
    match z {
        None => Some(ZoneKind::Beach),
        Some(ZoneKind::Beach) => Some(ZoneKind::Club),
        Some(ZoneKind::Club) => Some(ZoneKind::Street),
        Some(ZoneKind::Street) => Some(ZoneKind::Downtown),
        Some(ZoneKind::Downtown) => Some(ZoneKind::Private),
        Some(ZoneKind::Private) => None,
    }
}

fn entity_key_u64(e: Entity) -> u64 {
    public_api::entity_key_u64(e)
}

pub(crate) fn dist3(a: Vector3, b: Vector3) -> f32 {
    let (ax, ay, az) = (a.x, a.y, a.z);
    let (bx, by, bz) = (bx_val(b.x), bx_val(b.y), bx_val(b.z));
    let (dx, dy, dz) = (ax - bx, ay - by, az - bz);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn bx_val(v: f32) -> f32 { v }

fn read_game_clock(time_offset_min: f64) -> (f64, f32, String) {
    let m = natives::CLOCK::GET_CLOCK_MONTH().max(1) as f64;
    let d = natives::CLOCK::GET_CLOCK_DAY_OF_MONTH().max(1) as f64;
    let h = natives::CLOCK::GET_CLOCK_HOURS().clamp(0, 23);
    let min = natives::CLOCK::GET_CLOCK_MINUTES().clamp(0, 59);
    let mono = (m * 31.0 + d) * 1440.0 + (h as f64) * 60.0 + (min as f64) + time_offset_min;
    let hour = ((h as f32) + (min as f32) / 60.0 + ((time_offset_min / 60.0) as f32)).rem_euclid(24.0);
    (mono, hour, format!("{h:02}:{min:02}"))
}

fn read_worn_slots(ped: Entity) -> (ClothingSlots, usize, Vec<(u32, u32)>) {
    let mut buf = [VhWornPiece::default(); 32];
    let n = unsafe { sys::pedWorn(ped, buf.as_mut_ptr() as *mut c_void, buf.len() as i32) };
    if n < 0 {
        return (ClothingSlots::default(), 0, Vec::new());
    }
    let count = (n as usize).min(buf.len());
    let mut samples = Vec::with_capacity(count.min(6));
    for piece in buf.iter().take(count.min(6)) {
        samples.push((piece.category, piece.item));
    }
    let (top, bot, swim) = match count {
        0 => (100.0, 100.0, false),
        1..=2 => (90.0, 85.0, true),
        3..=4 => (68.0, 62.0, false),
        5..=6 => (38.0, 35.0, false),
        _ => (12.0, 10.0, false),
    };
    (
        ClothingSlots {
            top_exposure: top,
            bottom_exposure: bot,
            is_swimwear_or_underwear: swim,
            override_tag: None,
        },
        count,
        samples,
    )
}

const HEART_SIZE: i32 = 128;

fn pack_bgra(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let ai = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let ri = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let gi = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let bi = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    (ai << 24) | (ri << 16) | (gi << 8) | bi
}

fn color_rgb(rgba: u32) -> (f32, f32, f32) {
    (
        ((rgba >> 24) & 0xFF) as f32 / 255.0,
        ((rgba >> 16) & 0xFF) as f32 / 255.0,
        ((rgba >> 8) & 0xFF) as f32 / 255.0,
    )
}

fn build_heart_pixels(fill_pct: f32, fill_rgba: u32, out: &mut Vec<u32>) {
    let n = HEART_SIZE as usize;
    out.resize(n * n, 0);
    let fill_t = (fill_pct / 100.0).clamp(0.0, 1.0);
    let fill_y = -1.00 + fill_t * 2.14;
    let (fr, fg, fb) = color_rgb(fill_rgba);

    let heart_fn = |x: f32, y: f32| -> f32 {
        let t = x * x + y * y - 1.0;
        t * t * t - x * x * y * y * y
    };

    for iy in 0..n {
        let v = (iy as f32 + 0.5) / (n as f32);
        let py = 0.07 + (0.5 - v) * 2.46;
        for ix in 0..n {
            let u = (ix as f32 + 0.5) / (n as f32);
            let px = (u - 0.5) * 2.58;
            let val = heart_fn(px, py);
            let eps = 0.012;
            let dx = (heart_fn(px + eps, py) - heart_fn(px - eps, py)) / (2.0 * eps);
            let dy = (heart_fn(px, py + eps) - heart_fn(px, py - eps)) / (2.0 * eps);
            let grad = (dx * dx + dy * dy).sqrt().max(0.08);
            let sd = val / grad;

            // Внешняя мягкая граница сердца
            let inside_a = ((0.018 - sd) / 0.038).clamp(0.0, 1.0);
            if inside_a <= 0.001 {
                out[iy * n + ix] = 0;
                continue;
            }

            // Тёмное стекло внутри пустого сердца
            let mut r = 0.07;
            let mut g = 0.09;
            let mut b = 0.14;
            let mut a = 0.78 * inside_a;

            // Жидкое заполнение снизу вверх
            if fill_t > 0.005 {
                let wave = (px * 3.8).sin() * 0.018 * (1.0 - (fill_t - 0.5).abs() * 1.6).max(0.0);
                let fill_a = ((fill_y + wave - py) / 0.055 + 0.5).clamp(0.0, 1.0);
                if fill_a > 0.001 {
                    let depth = ((py + 1.0) / 2.14).clamp(0.0, 1.0);
                    let shine = 0.78 + 0.30 * depth;
                    let nr = (fr * shine).min(1.0);
                    let ng = (fg * shine).min(1.0);
                    let nb = (fb * shine).min(1.0);
                    // Слегка подсвеченный край уровня жидкости
                    let rim = (1.0 - ((fill_y + wave - py).abs() / 0.055)).clamp(0.0, 1.0) * 0.25;
                    let lr = (nr + rim).min(1.0);
                    let lg = (ng + rim).min(1.0);
                    let lb = (nb + rim).min(1.0);
                    r = r * (1.0 - fill_a) + lr * fill_a;
                    g = g * (1.0 - fill_a) + lg * fill_a;
                    b = b * (1.0 - fill_a) + lb * fill_a;
                    a = (a * (1.0 - fill_a) + 0.96 * fill_a) * inside_a;
                }
            }

            // Тонкий блик сверху-слева
            let spec = ((px + 0.42).powi(2) + (py - 0.55).powi(2)).sqrt();
            if spec < 0.32 && sd < -0.04 {
                let sp = (1.0 - spec / 0.32) * 0.16;
                r = (r + sp).min(1.0);
                g = (g + sp).min(1.0);
                b = (b + sp).min(1.0);
            }

            // Чёткий контур
            let border = (1.0 - ((sd + 0.028).abs() / 0.042)).clamp(0.0, 1.0);
            if border > 0.001 {
                let br = fr * 0.75 + 0.25;
                let bg = fg * 0.75 + 0.25;
                let bb = fb * 0.75 + 0.25;
                r = r * (1.0 - border * 0.9) + br * border * 0.9;
                g = g * (1.0 - border * 0.9) + bg * border * 0.9;
                b = b * (1.0 - border * 0.9) + bb * border * 0.9;
                a = a.max(border * 0.95) * inside_a;
            }

            out[iy * n + ix] = pack_bgra(r, g, b, a);
        }
    }
}

pub(crate) fn ensure_heart_texture(rt: &mut Runtime, fill_pct: f32, fill_rgba: u32, state_key: u32) -> i32 {
    let pct_i = fill_pct.round().clamp(0.0, 100.0) as i32;
    if rt.heart_tex >= 0 && rt.heart_last_pct == pct_i && rt.heart_last_state == state_key {
        return rt.heart_tex;
    }
    build_heart_pixels(fill_pct, fill_rgba, &mut rt.heart_buf);
    if rt.heart_tex < 0 {
        rt.heart_tex = unsafe {
            sys::createTextureFromPixels(rt.heart_buf.as_ptr(), HEART_SIZE, HEART_SIZE)
        };
    } else {
        unsafe {
            sys::setTexturePixels(rt.heart_tex, rt.heart_buf.as_ptr(), HEART_SIZE, HEART_SIZE);
        }
    }
    rt.heart_last_pct = pct_i;
    rt.heart_last_state = state_key;
    rt.heart_tex
}

pub(crate) fn stage_color(stage: Stage, paused: bool, afterglow: bool) -> u32 {
    if paused {
        return 0xFF9E44FF;
    }
    if afterglow {
        return 0x5CC8FFFF;
    }
    match stage {
        Stage::Calm => 0x8AA0B8FF,
        Stage::Warm => 0x7ED957FF,
        Stage::Aroused => 0xF5C542FF,
        Stage::Hot => 0xFF7A33FF,
        Stage::Peak => 0xFF3366FF,
    }
}


fn claim_menu_key(vk: u32, old_claim: i32) -> i32 {
    let m = MODULE_PTR.load(Ordering::Relaxed);
    if old_claim > 0 {
        unsafe { sys::inputRelease(old_claim) };
    }
    let key = vk as i32;
    let owner = cstr("Pulse");
    let label = cstr("Pulse menu");
    let id = unsafe { sys::inputClaim(m, owner.as_ptr(), &key, 1, label.as_ptr()) };
    if let Some(mtx) = CLEANUP_STATE.get() {
        if let Ok(mut ch) = mtx.lock() {
            ch.claim_id = id;
        }
    }
    id
}

fn set_menu_open(rt: &mut Runtime, open: bool) {
    if rt.menu_open == open {
        return;
    }
    rt.menu_open = open;
    rt.waiting_rebind_target = 0;
    let m = MODULE_PTR.load(Ordering::Relaxed);
    if open {
        let name = cstr("Pulse Menu");
        rt.owner_id = unsafe { sys::inputOwnerPush(m, name.as_ptr(), VH_BLOCK_KEYBOARD | VH_BLOCK_PAD_NAV | VH_BLOCK_MOUSE) };
    } else if rt.owner_id > 0 {
        unsafe { sys::inputOwnerPop(rt.owner_id) };
        rt.owner_id = 0;
    }
    if let Some(mtx) = CLEANUP_STATE.get() {
        if let Ok(mut ch) = mtx.lock() {
            ch.owner_id = rt.owner_id;
        }
    }
}

pub(crate) fn push_log(rt: &mut Runtime, clock: &str, msg: String) {
    let line = format!("[{clock}] {msg}");
    log_line(&line);
    rt.events_log.push_front(line);
    while rt.events_log.len() > 60 {
        rt.events_log.pop_back();
    }
}

fn find_npc_entity(rt: &Runtime, target: ActorKey) -> Option<Entity> {
    if rt.focus_npc.key == Some(target) && rt.focus_npc.entity.valid() {
        return Some(rt.focus_npc.entity);
    }
    for &(ent, key, _, _) in &rt.overhead_entities {
        if key == target && ent.valid() {
            return Some(ent);
        }
    }
    None
}

fn release_held_npc(rt: &mut Runtime, reason: &str, clock: &str) -> Option<Entity> {
    let held = rt.held_npc.take()?;
    if held.entity.valid()
        && natives::ENTITY::DOES_ENTITY_EXIST(held.entity)
        && !natives::ENTITY::IS_ENTITY_DEAD(held.entity)
    {
        natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(held.entity, false);
        natives::PED::SET_PED_KEEP_TASK(held.entity, false);
        natives::TASK::CLEAR_PED_TASKS(held.entity, true, false);
        natives::TASK::TASK_WANDER_STANDARD(held.entity, 10.0, 10);
    }
    push_log(rt, clock, format!("NPC отпущен ({reason})"));
    Some(held.entity)
}

fn release_single_ostim_actor(
    rt: &mut Runtime,
    key: ActorKey,
    intensity: f32,
    now_game_min: f64,
    real_sec: f64,
    clock: &str,
    tag: &str,
) {
    let msg = with_core_mut(|core| {
        let eng = &mut core.engine;
        let (end_stat, int_adj, label) = match key {
            ActorKey::Hero(h) => {
                let hero_end = eng.config.hero(h).endurance_mult;
                let hero_var = 0.92 + 0.16 * quick_rand01((real_sec * 1000.0) as u64 ^ 0x1111);
                (hero_end, (intensity * hero_var).clamp(0.3, 2.5), "ГГ")
            }
            ActorKey::Npc(npc_seed) => {
                if eng.get_state(key).is_none() {
                    let ctx = WorldContext {
                        zone: core.last_zone,
                        hour: 12.0,
                        game_minutes: now_game_min,
                        real_seconds: real_sec,
                    };
                    eng.ensure_npc(npc_seed, ActorMeta::adult_human(Sex::Other), &ctx);
                }
                let npc_age_end = eng.get_state(key).map(|s| s.meta.age.endurance()).unwrap_or(1.0);
                let npc_var = 0.70 + 0.50 * quick_rand01(npc_seed ^ 0x99AA_55FF);
                let npc_end = (npc_age_end * npc_var).clamp(0.35, 2.5);
                let npc_int = (intensity * (0.80 + 0.40 * quick_rand01(npc_seed ^ 0x1234_ABCD))).clamp(0.3, 2.5);
                (npc_end, npc_int, "Партнёр")
            }
        };
        let out = eng.trigger_release(key, int_adj, end_stat, now_game_min, real_sec)?;
        core.state_dirty = true;
        Some(format!(
            "{tag} | {label}: -{:.0}% (ост={:.0}%, AG={:.0}м, #{})",
            out.drop_amount,
            eng.get(key),
            out.afterglow_min,
            out.session_count
        ))
    })
    .flatten();
    if let Some(m) = msg {
        push_log(rt, clock, m);
    }
}

fn release_ostim_actors(
    rt: &mut Runtime,
    partner_hint: Option<Entity>,
    intensity: f32,
    now_game_min: f64,
    real_sec: f64,
    clock: &str,
    tag: &str,
) {
    let hk = ActorKey::Hero(rt.active_hero);
    let partner_key = partner_hint
        .map(|e| ActorKey::Npc(entity_key_u64(e)))
        .or_else(|| rt.ostim_partner_key.take())
        .or_else(|| {
            if rt.focus_npc.distance <= 5.0 {
                rt.focus_npc.key
            } else {
                None
            }
        });
    rt.ostim_partner_key = None;

    release_single_ostim_actor(rt, hk, intensity, now_game_min, real_sec, clock, tag);
    if let Some(nk) = partner_key {
        release_single_ostim_actor(rt, nk, intensity, now_game_min, real_sec, clock, tag);
    }
}

fn hold_npc_for_ostim(rt: &mut Runtime, ent: Entity, real_sec: f64, clock: &str, source: &str) {
    if !ent.valid()
        || !natives::ENTITY::DOES_ENTITY_EXIST(ent)
        || natives::ENTITY::IS_ENTITY_DEAD(ent)
    {
        return;
    }
    if rt.held_npc.as_ref().is_some_and(|h| h.entity == ent) {
        return;
    }
    if rt.held_npc.is_some() {
        release_held_npc(rt, "смена цели", clock);
    }
    // Мягкое удержание: не FREEZE_ENTITY_POSITION, NPC дышит/стоит естественно и не убегает.
    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(ent);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent, true);
    natives::PED::SET_PED_KEEP_TASK(ent, true);
    natives::TASK::CLEAR_PED_TASKS(ent, true, false);
    natives::TASK::TASK_STAND_STILL(ent, 10_000);
    rt.held_npc = Some(HeldNpc {
        entity: ent,
        started_sec: real_sec,
        last_refresh_sec: real_sec,
        scene_started: false,
    });
    rt.ostim_partner_key = Some(ActorKey::Npc(entity_key_u64(ent)));
    push_log(rt, clock, format!("NPC удержан на месте ({source})"));
}

fn tick_held_npc(rt: &mut Runtime, player: Entity, real_sec: f64, clock: &str) {
    let Some(held) = rt.held_npc.as_ref() else {
        return;
    };
    let ent = held.entity;
    let scene_started = held.scene_started;
    let started_sec = held.started_sec;
    let last_refresh_sec = held.last_refresh_sec;

    if !ent.valid() || !natives::ENTITY::DOES_ENTITY_EXIST(ent) || natives::ENTITY::IS_ENTITY_DEAD(ent) {
        rt.held_npc = None;
        if !scene_started {
            rt.ostim_partner_key = None;
        }
        push_log(rt, clock, "Удержание NPC сброшено (исчез/мёртв)".into());
        return;
    }

    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let npos = natives::ENTITY::GET_ENTITY_COORDS(ent, true);
    let dist = dist3(ppos, npos);
    let max_dist = if scene_started { 30.0 } else { 15.0 };
    if dist > max_dist {
        release_held_npc(rt, "игрок отошёл", clock);
        if !scene_started {
            rt.ostim_partner_key = None;
        }
        return;
    }
    if !scene_started && (real_sec - started_sec) >= 45.0 {
        release_held_npc(rt, "таймаут ожидания сцены (45с)", clock);
        rt.ostim_partner_key = None;
        return;
    }
    // Пока сцена ещё не запустилась — мягко продлеваем ожидание на месте.
    // Когда сцена уже идёт (scene_started), TASK_STAND_STILL не трогаем, чтобы не мешать OStimGTA.
    if !scene_started && (real_sec - last_refresh_sec) >= 4.0 {
        natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent, true);
        natives::TASK::TASK_STAND_STILL(ent, 10_000);
        if let Some(ref mut h) = rt.held_npc {
            h.last_refresh_sec = real_sec;
        }
    }
}

pub(crate) fn hero_name(h: HeroId, lang: Language) -> &'static str {
    match (h, lang) {
        (HeroId::Lucia, Language::Ru) => "Люсия",
        (HeroId::Lucia, Language::En) => "Lucia",
        (HeroId::Jason, Language::Ru) => "Джейсон",
        (HeroId::Jason, Language::En) => "Jason",
    }
}

pub(crate) fn other_hero_name(h: HeroId, lang: Language) -> &'static str {
    match (h, lang) {
        (HeroId::Lucia, Language::Ru) => "Джейсону",
        (HeroId::Lucia, Language::En) => "Jason",
        (HeroId::Jason, Language::Ru) => "Люсии",
        (HeroId::Jason, Language::En) => "Lucia",
    }
}

pub(crate) fn sex_label(s: Sex, lang: Language) -> &'static str {
    match (s, lang) {
        (Sex::Female, Language::Ru) => "Ж",
        (Sex::Female, Language::En) => "F",
        (Sex::Male, Language::Ru) => "М",
        (Sex::Male, Language::En) => "M",
        (Sex::Other, _) => "?",
    }
}


pub(crate) fn spawn_test_npc_named(model_name: &str, player: Entity, label: &str) -> Option<Entity> {
    let key = vicehook::model_key(model_name);
    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let fwd = natives::ENTITY::GET_ENTITY_FORWARD_VECTOR(player);
    let h = natives::ENTITY::GET_ENTITY_HEADING(player);
    let spawn_pos = Vector3::new(ppos.x + fwd.x * 2.3, ppos.y + fwd.y * 2.3, ppos.z);
    let ped_heading = (h.to_radians() + std::f32::consts::PI).rem_euclid(std::f32::consts::PI * 2.0);
    let mut out_ent = Entity::default();
    let ok = unsafe { sys::spawnPed(key, spawn_pos, ped_heading, &mut out_ent) };
    if ok != 0 && out_ent.valid() {
        notify(&format!("Заспавнен {label}"));
        Some(out_ent)
    } else {
        notify(&format!("Не удалось заспавнить {label}"));
        None
    }
}

fn spawn_ped_at(model_name: &str, pos: Vector3, heading_rad: f32) -> Option<Entity> {
    let key = vicehook::model_key(model_name);
    let mut out_ent = Entity::default();
    let ok = unsafe { sys::spawnPed(key, pos, heading_rad, &mut out_ent) };
    if ok != 0 && out_ent.valid() {
        Some(out_ent)
    } else {
        None
    }
}

pub(crate) fn spawn_aroused_npc(
    rt: &mut Runtime,
    player: Entity,
    is_male: bool,
    arousal: f32,
    now_game_min: f64,
    real_sec: f64,
    clock: &str,
) -> Option<Entity> {
    let (model_name, label) = if is_male {
        MALE_SPAWNS[rt.spawn_m_idx]
    } else {
        FEMALE_SPAWNS[rt.spawn_f_idx]
    };
    let sex = if is_male { Sex::Male } else { Sex::Female };
    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let fwd = natives::ENTITY::GET_ENTITY_FORWARD_VECTOR(player);
    let h = natives::ENTITY::GET_ENTITY_HEADING(player);
    let spawn_pos = Vector3::new(ppos.x + fwd.x * 2.6, ppos.y + fwd.y * 2.6, ppos.z);
    let ped_heading = (h.to_radians() + std::f32::consts::PI).rem_euclid(std::f32::consts::PI * 2.0);
    let ent = spawn_ped_at(model_name, spawn_pos, ped_heading)?;
    let id = entity_key_u64(ent);
    let key = ActorKey::Npc(id);
    let ctx = WorldContext {
        zone: rt.last_zone,
        hour: 12.0,
        game_minutes: now_game_min,
        real_seconds: real_sec,
    };
    with_core_mut(|c| {
        c.engine.ensure_npc(id, ActorMeta::adult_human(sex), &ctx);
        c.engine.set(key, arousal, real_sec);
        if let Some(st) = c.engine.store.get_mut(key) {
            st.afterglow_remaining_min = 0.0;
            st.afterglow_growth_mult = 1.0;
        }
    });
    rt.initiative_cooldowns.remove(&key);
    rt.flirt_cooldowns.remove(&key);
    rt.last_scan_sec = -10.0;
    rt.last_initiative_scan_sec = -5.0;
    push_log(rt, clock, format!("Спавн возбуждённого NPC: {label} ({}, {arousal:.0}%)", sex_label(sex, current_lang())));
    notify(&format!("Заспавнен {label} ({arousal:.0}%)"));
    Some(ent)
}

pub(crate) fn spawn_flirt_pair_debug(
    rt: &mut Runtime,
    player: Entity,
    now_game_min: f64,
    real_sec: f64,
    clock: &str,
) -> bool {
    let (m_f, _) = FEMALE_SPAWNS[rt.spawn_f_idx];
    let (m_m, _) = MALE_SPAWNS[rt.spawn_m_idx];
    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let fwd = natives::ENTITY::GET_ENTITY_FORWARD_VECTOR(player);
    let rx = fwd.y;
    let ry = -fwd.x;
    let center = Vector3::new(ppos.x + fwd.x * 2.8, ppos.y + fwd.y * 2.8, ppos.z);
    let pos_a = Vector3::new(center.x - rx * 0.95, center.y - ry * 0.95, center.z);
    let pos_b = Vector3::new(center.x + rx * 0.95, center.y + ry * 0.95, center.z);
    let head_ab = (pos_b.y - pos_a.y).atan2(pos_b.x - pos_a.x) - std::f32::consts::FRAC_PI_2;
    let head_ba = head_ab + std::f32::consts::PI;

    let Some(ent_a) = spawn_ped_at(m_f, pos_a, head_ab) else {
        notify("Не удалось заспавнить пару (Ж)");
        return false;
    };
    let Some(ent_b) = spawn_ped_at(m_m, pos_b, head_ba) else {
        notify("Не удалось заспавнить пару (М)");
        return false;
    };

    finish_npc_flirt(rt, 0.0, real_sec, None, clock);
    let id_a = entity_key_u64(ent_a);
    let id_b = entity_key_u64(ent_b);
    let key_a = ActorKey::Npc(id_a);
    let key_b = ActorKey::Npc(id_b);
    let ctx = WorldContext {
        zone: rt.last_zone,
        hour: 12.0,
        game_minutes: now_game_min,
        real_seconds: real_sec,
    };
    with_core_mut(|c| {
        for (id, key, sex) in [(id_a, key_a, Sex::Female), (id_b, key_b, Sex::Male)] {
            c.engine.ensure_npc(id, ActorMeta::adult_human(sex), &ctx);
            c.engine.set(key, 100.0, real_sec);
            if let Some(st) = c.engine.store.get_mut(key) {
                st.afterglow_remaining_min = 0.0;
                st.afterglow_growth_mult = 1.0;
            }
        }
    });
    rt.flirt_cooldowns.remove(&key_a);
    rt.flirt_cooldowns.remove(&key_b);
    rt.initiative_cooldowns.remove(&key_a);
    rt.initiative_cooldowns.remove(&key_b);

    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(ent_a);
    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(ent_b);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_a, true);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_b, true);
    natives::PED::SET_PED_KEEP_TASK(ent_a, true);
    natives::PED::SET_PED_KEEP_TASK(ent_b, true);
    natives::TASK::CLEAR_PED_TASKS(ent_a, true, false);
    natives::TASK::CLEAR_PED_TASKS(ent_b, true, false);
    natives::TASK::TASK_GO_TO_ENTITY(ent_a, ent_b, -1, 1.15, 1.35);
    natives::TASK::TASK_STAND_STILL(ent_b, 2_500);
    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(ent_b, pos_a, 2_000);
    set_cleanup_flirt_peds(ent_a, ent_b);

    rt.npc_flirt = Some(NpcFlirt {
        key_a,
        ent_a,
        sex_a: Sex::Female,
        key_b,
        ent_b,
        sex_b: Sex::Male,
        phase: NpcFlirtPhase::Approaching,
        started_sec: real_sec,
        phase_started_sec: real_sec,
        flirt_duration_sec: 10.0,
        last_task_sec: real_sec,
        last_aura_sec: real_sec,
    });
    rt.last_scan_sec = -10.0;
    push_log(rt, clock, "Спавн пары флирта (Ж+М, 100%) — запуск сближения!".into());
    notify("Заспавнена пара флирта (Ж+М 100%)");
    true
}

fn handle_key(rt: &mut Runtime, vk: u32, clock: &str, now_game_min: f64, real_sec: f64) {
    if rt.waiting_rebind_target != 0 {
        let target = rt.waiting_rebind_target;
        if vk == VK_ESCAPE {
            rt.waiting_rebind_target = 0;
            push_log(rt, clock, "Смена клавиши отменена".into());
        } else if (1..=254).contains(&vk) {
            let kn = key_name(vk);
            if target == 1 {
                with_core_mut(|c| c.engine.config.menu_vk = vk);
                rt.claim_id = claim_menu_key(vk, rt.claim_id);
                notify(&format!("Новая клавиша меню: {kn}"));
                push_log(rt, clock, format!("Клавиша меню -> {kn} (0x{vk:02X})"));
            } else {
                with_core_mut(|c| c.engine.config.approach_vk = vk);
                notify(&format!("Новая клавиша подката: {kn}"));
                push_log(rt, clock, format!("Клавиша подката -> {kn} (0x{vk:02X})"));
            }
            with_core(|c| save_config(&rt.ini_path, &c.engine.config));
            rt.waiting_rebind_target = 0;
        }
        return;
    }

    let (menu_vk, approach_vk, partner_calls_enabled, partner_cd_h) = with_core(|c| {
        (
            c.engine.config.menu_vk,
            c.engine.config.approach_vk,
            c.engine.config.partner_calls_enabled,
            c.engine.config.partner_call_cooldown_hours,
        )
    })
    .unwrap_or((0xDD, 0x4A, false, 12.0));

    if vk == menu_vk {
        set_menu_open(rt, !rt.menu_open);
        return;
    }

    // Во время активной сцены OStimGTA не перехватываем J (фоторежим OStim 5.8+), K, Y, N.
    if ostim_in_scene(rt) {
        if !rt.menu_open {
            return;
        }
    }

    // Хоткей K: звонок напарнику при высоком возбуждении
    if !rt.menu_open && vk == VK_K && partner_calls_enabled {
        let hk = ActorKey::Hero(rt.active_hero);
        let call_arousal = with_core(|c| c.engine.get_state(hk).map(|s| s.arousal).unwrap_or(0.0)).unwrap_or(0.0);
        if call_arousal >= 75.0 && (now_game_min - rt.last_partner_call_min) >= (partner_cd_h as f64 * 60.0) {
            rt.last_partner_call_min = now_game_min;
            let other = other_hero_name(rt.active_hero, current_lang());
            notify(&format!("Звонок {other}..."));
            push_log(rt, clock, format!("Звонок {other} на пике возбуждения"));
            emit_event("pulse:partner_call", &format!(r#"{{"caller":"{:?}","arousal":{:.1}}}"#, rt.active_hero, call_arousal));
        }
    }

    if !rt.menu_open && real_sec < rt.spark_until_sec && rt.spark_npc_key.is_some() {
        if vk == VK_Y {
            let spark_ent = rt
                .spark_npc_entity
                .filter(|e| e.valid() && natives::ENTITY::DOES_ENTITY_EXIST(*e))
                .or_else(|| rt.spark_npc_key.and_then(|sk| find_npc_entity(rt, sk)));
            if let Some(ent) = spark_ent {
                hold_npc_for_ostim(rt, ent, real_sec, clock, "искра [Y]");
                rt.pending_ostim_start = Some(ent);
            }
            dismiss_spark(rt, real_sec, true);
            notify("Искра принята — открываю OStimGTA...");
            push_log(rt, clock, "Искра принята [Y] -> OStimGTA".into());
            emit_event("pulse:spark_accepted", r#"{"action":"ostim"}"#);
            return;
        }
        if vk == VK_N {
            if rt.spark_is_initiative {
                if let Some(sk) = rt.spark_npc_key {
                    rt.initiative_cooldowns.insert(sk, real_sec + 60.0);
                }
            }
            dismiss_spark(rt, real_sec + 20.0, false);
            let hk = ActorKey::Hero(rt.active_hero);
            let is_peak = with_core_mut(|c| {
                let Some(st) = c.engine.store.get_mut(hk) else {
                    return false;
                };
                if st.arousal >= 90.0 {
                    st.peak_impatience_sec = (st.peak_impatience_sec + 8.0).min(3600.0);
                    let cur = st.arousal;
                    c.engine.mod_external(hk, (100.0 - cur).min(2.5), real_sec);
                    c.state_dirty = true;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if is_peak {
                notify("Отказ от искры — напряжение на пределе!");
                push_log(rt, clock, "Искра отклонена [N] (на пределе — нетерпение растёт)".into());
            } else {
                notify("Отказ от искры.");
                push_log(rt, clock, "Искра отклонена [N]".into());
            }
            emit_event("pulse:spark_declined", r#"{"action":"decline"}"#);
            return;
        }
    }

    // Резервный хоткей подката к ближайшему NPC (по умолчанию J)
    if !rt.menu_open && vk == approach_vk {
        if let Some((ent, nk, sex)) = rt.vanilla_prompt_target {
            if ent.valid() && natives::ENTITY::DOES_ENTITY_EXIST(ent) {
                try_approach_npc(rt, ent, nk, sex, real_sec, clock, "хоткей [J]");
                return;
            }
        }
        if let Some(nk) = rt.focus_npc.key {
            if rt.focus_npc.distance <= 4.5 && rt.focus_npc.entity.valid() {
                try_approach_npc(
                    rt,
                    rt.focus_npc.entity,
                    nk,
                    rt.focus_npc.sex,
                    real_sec,
                    clock,
                    "хоткей [J]",
                );
                return;
            }
        }
    }

    // Ручное открытие OStimGTA клавишей ';' (Ж): скрываем предложение искры и мягко удерживаем ближайшего NPC.
    if !rt.menu_open && vk == VK_OEM_1 as u32 {
        let has_near = rt.focus_npc.entity.valid() && rt.focus_npc.distance <= 8.0;
        if has_near {
            let npc_ent = rt.focus_npc.entity;
            hold_npc_for_ostim(rt, npc_ent, real_sec, clock, "OStimGTA [;]");
        }
        if dismiss_spark(rt, real_sec, has_near) {
            push_log(rt, clock, "Предложение искры скрыто (открыт OStimGTA [;])".into());
        }
    }

    if !rt.menu_open {
        return;
    }

    match vk {
        VK_ESCAPE => set_menu_open(rt, false),
        VK_E | VK_NEXT => {
            rt.tab = rt.tab.next();
            rt.cursor = 0;
            rt.log_scroll = 0;
        }
        VK_Q | VK_PRIOR => {
            rt.tab = rt.tab.prev();
            rt.cursor = 0;
            rt.log_scroll = 0;
        }
        VK_A | VK_D => {
            if rt.tab == MenuTab::Settings {
                let d = if vk == VK_A { -1.0 } else { 1.0 };
                rt.settings_cat = wrap_idx(rt.settings_cat, 4, d);
                rt.cursor = 0;
            }
        }
        VK_DOWN => {
            if rt.tab == MenuTab::Log {
                let max_s = rt.events_log.len().saturating_sub(19);
                rt.log_scroll = (rt.log_scroll + 1).min(max_s);
            } else {
                let cnt = tab_item_count(rt);
                if cnt > 0 {
                    rt.cursor = (rt.cursor + 1) % cnt;
                }
            }
        }
        VK_UP => {
            if rt.tab == MenuTab::Log {
                rt.log_scroll = rt.log_scroll.saturating_sub(1);
            } else {
                let cnt = tab_item_count(rt);
                if cnt > 0 {
                    rt.cursor = (rt.cursor + cnt - 1) % cnt;
                }
            }
        }
        VK_LEFT | VK_RIGHT | VK_RETURN => {
            let dir = match vk {
                VK_LEFT => -1.0_f32,
                _ => 1.0_f32,
            };
            let is_enter = vk == VK_RETURN;
            apply_menu_action(rt, rt.tab, rt.cursor, dir, is_enter, clock, now_game_min, real_sec);
        }
        _ => {}
    }
}

fn quick_rand01(seed: u64) -> f32 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 40) as f32) / ((1u64 << 24) as f32)
}

fn head_yaw_deg(ped: Entity, target_pos: Vector3, max_deg: f32) -> Option<(f32, f32)> {
    let pos = natives::ENTITY::GET_ENTITY_COORDS(ped, true);
    let fwd = natives::ENTITY::GET_ENTITY_FORWARD_VECTOR(ped);
    let dx = target_pos.x - pos.x;
    let dy = target_pos.y - pos.y;
    if (dx * dx + dy * dy) < 0.01 {
        return None;
    }
    let dot = fwd.x * dx + fwd.y * dy;
    let cross = fwd.x * dy - fwd.y * dx;
    let angle_deg = cross.atan2(dot).to_degrees();
    Some((angle_deg.clamp(-max_deg, max_deg), angle_deg.abs()))
}

fn apply_mutual_head_focus(rt: &mut Runtime, player: Entity, npc_ent: Entity, real_sec: f64) {
    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let npos = natives::ENTITY::GET_ENTITY_COORDS(npc_ent, true);
    if let Some((p_yaw, _)) = head_yaw_deg(player, npos, 55.0) {
        unsafe { sys::pedBoneRotationSet(player, BONE_SKEL_HEAD, p_yaw, 0.0, 0.0) };
        rt.head_look_active = true;
        rt.last_head_look_sec = real_sec;
    }
    if let Some((n_yaw, _)) = head_yaw_deg(npc_ent, ppos, 55.0) {
        unsafe { sys::pedBoneRotationSet(npc_ent, BONE_SKEL_HEAD, n_yaw, 0.0, 0.0) };
    }
}

fn dismiss_spark(rt: &mut Runtime, cooldown_until_sec: f64, keep_npc_held: bool) -> bool {
    let npc_ent = rt.spark_npc_entity.take();
    let was_active = rt.spark_npc_key.take().is_some() || rt.spark_until_sec > 0.0 || npc_ent.is_some();
    rt.spark_npc_sex = Sex::Other;
    rt.spark_until_sec = 0.0;
    rt.spark_is_initiative = false;
    if cooldown_until_sec > rt.last_mutual_check_sec {
        rt.last_mutual_check_sec = cooldown_until_sec;
    }
    let player = natives::PLAYER::PLAYER_PED_ID();
    if player.valid() && rt.head_look_active {
        unsafe { sys::pedBoneRotationClear(player, BONE_SKEL_HEAD) };
        rt.head_look_active = false;
    }
    if let Some(ent) = npc_ent {
        if ent.valid()
            && natives::ENTITY::DOES_ENTITY_EXIST(ent)
            && !natives::ENTITY::IS_ENTITY_DEAD(ent)
        {
            unsafe { sys::pedBoneRotationClear(ent, BONE_SKEL_HEAD) };
            natives::PED::SET_PED_CAN_HEAD_IK(ent, true);
            if !keep_npc_held && !rt.held_npc.as_ref().is_some_and(|h| h.entity == ent) {
                natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent, false);
                natives::PED::SET_PED_KEEP_TASK(ent, false);
                natives::TASK::CLEAR_PED_TASKS(ent, true, false);
                natives::TASK::TASK_WANDER_STANDARD(ent, 10.0, 10);
            }
        }
    }
    was_active
}

fn tick_spark_focus(
    rt: &mut Runtime,
    player: Entity,
    in_combat: bool,
    wanted: bool,
    real_sec: f64,
    clock: &str,
) {
    if rt.spark_npc_key.is_none() {
        return;
    }
    let Some(npc_ent) = rt.spark_npc_entity else {
        dismiss_spark(rt, real_sec, false);
        return;
    };
    if real_sec >= rt.spark_until_sec
        || in_combat
        || wanted
        || rt.ostim_scene_start_sec.is_some()
        || !npc_ent.valid()
        || !natives::ENTITY::DOES_ENTITY_EXIST(npc_ent)
        || natives::ENTITY::IS_ENTITY_DEAD(npc_ent)
    {
        dismiss_spark(rt, real_sec, rt.ostim_scene_start_sec.is_some());
        return;
    }

    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let npos = natives::ENTITY::GET_ENTITY_COORDS(npc_ent, true);
    if dist3(ppos, npos) > 9.0 {
        dismiss_spark(rt, real_sec, false);
        push_log(rt, clock, "Искра угасла (разошлись)".into());
        return;
    }

    // Непрерывный зрительный/головной контакт обоих партнёров на время инициации
    apply_mutual_head_focus(rt, player, npc_ent, real_sec);

    if !rt.menu_open && (real_sec - rt.spark_last_turn_sec) >= 1.0 {
        rt.spark_last_turn_sec = real_sec;
        natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(npc_ent, true);
        natives::TASK::TASK_STAND_STILL(npc_ent, 4_000);
        if let Some((_, npc_off)) = head_yaw_deg(npc_ent, ppos, 180.0) {
            if npc_off > 15.0 {
                natives::TASK::TASK_TURN_PED_TO_FACE_COORD(npc_ent, ppos, 4_000);
            }
        }
        if natives::PED::IS_PED_STOPPED(player) || natives::ENTITY::GET_ENTITY_SPEED(player) < 0.2 {
            if let Some((_, p_off)) = head_yaw_deg(player, npos, 180.0) {
                if p_off > 25.0 {
                    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(player, npos, 1_200);
                }
            }
        }
    }
}

fn set_cleanup_approach_ped(ent: Entity) {
    if let Some(mtx) = CLEANUP_STATE.get() {
        if let Ok(mut ch) = mtx.lock() {
            ch.active_approach_ped = ent;
        }
    }
}

fn set_cleanup_flirt_peds(a: Entity, b: Entity) {
    if let Some(mtx) = CLEANUP_STATE.get() {
        if let Ok(mut ch) = mtx.lock() {
            ch.active_flirt_peds = [a, b];
        }
    }
}

fn release_ped_control(ent: Entity) {
    if ent.valid() && natives::ENTITY::DOES_ENTITY_EXIST(ent) && !natives::ENTITY::IS_ENTITY_DEAD(ent) {
        unsafe { sys::pedBoneRotationClear(ent, BONE_SKEL_HEAD) };
        natives::TASK::TASK_CLEAR_LOOK_AT(ent);
        natives::PED::SET_PED_CAN_HEAD_IK(ent, true);
        natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent, false);
        natives::PED::SET_PED_KEEP_TASK(ent, false);
        natives::TASK::CLEAR_PED_TASKS(ent, true, false);
        natives::TASK::TASK_WANDER_STANDARD(ent, 10.0, 10);
    }
}

fn cancel_approaching_npc(
    rt: &mut Runtime,
    cooldown_sec: f64,
    real_sec: f64,
    reason: Option<&str>,
    clock: &str,
) {
    let Some(app) = rt.approaching_npc.take() else {
        return;
    };
    set_cleanup_approach_ped(Entity::default());
    rt.initiative_cooldowns.insert(app.key, real_sec + cooldown_sec);
    if !rt.held_npc.as_ref().is_some_and(|h| h.entity == app.entity)
        && rt.spark_npc_entity != Some(app.entity)
    {
        release_ped_control(app.entity);
    }
    if let Some(r) = reason {
        push_log(rt, clock, format!("Подход NPC ({}) отменён: {r}", sex_label(app.sex, current_lang())));
    }
}

fn start_initiative_spark(
    rt: &mut Runtime,
    player: Entity,
    nk: ActorKey,
    npc_ent: Entity,
    npc_sex: Sex,
    hero_arousal: f32,
    npc_arousal: f32,
    sex_w: f32,
    real_sec: f64,
    clock: &str,
) {
    let hk = ActorKey::Hero(rt.active_hero);
    let h_boost = (5.0 * sex_w).clamp(1.5, 10.0);
    with_core_mut(|c| {
        c.engine.mod_external(hk, h_boost, real_sec);
        c.engine.mod_external(nk, 5.0, real_sec);
        c.state_dirty = true;
    });
    rt.spark_npc_key = Some(nk);
    rt.spark_npc_entity = Some(npc_ent);
    rt.spark_npc_sex = npc_sex;
    rt.spark_until_sec = real_sec + 12.0;
    rt.spark_last_turn_sec = real_sec;
    rt.spark_is_initiative = true;
    rt.initiative_cooldowns.insert(nk, real_sec + 45.0);

    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let npos = natives::ENTITY::GET_ENTITY_COORDS(npc_ent, true);
    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(npc_ent);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(npc_ent, true);
    natives::PED::SET_PED_KEEP_TASK(npc_ent, true);
    natives::PED::SET_PED_CAN_HEAD_IK(npc_ent, false);
    natives::TASK::TASK_CLEAR_LOOK_AT(npc_ent);
    natives::TASK::CLEAR_PED_TASKS(npc_ent, true, false);
    natives::TASK::TASK_STAND_STILL(npc_ent, 12_000);
    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(npc_ent, ppos, 12_000);

    if natives::PED::IS_PED_STOPPED(player) || natives::ENTITY::GET_ENTITY_SPEED(player) < 0.25 {
        natives::TASK::TASK_TURN_PED_TO_FACE_COORD(player, npos, 1_500);
    }
    apply_mutual_head_focus(rt, player, npc_ent, real_sec);

    let msg = format!(
        "Инициатива NPC! Подошёл к вам ({}, {:.0}% -> {:.0}%)",
        sex_label(npc_sex, current_lang()),
        npc_arousal,
        hero_arousal
    );
    notify(&msg);
    push_log(rt, clock, msg);
    emit_event(
        "pulse:mutual_spark",
        &format!(
            r#"{{"hero":"{:?}","hero_arousal":{:.1},"npc_arousal":{:.1},"source":"npc_initiative"}}"#,
            rt.active_hero, hero_arousal, npc_arousal
        ),
    );
}

fn tick_approaching_npc(
    rt: &mut Runtime,
    player: Entity,
    in_combat: bool,
    wanted: bool,
    real_sec: f64,
    clock: &str,
) {
    let player_in_veh = natives::PED::IS_PED_IN_ANY_VEHICLE(player, true, false, false)
        || !natives::PED::IS_PED_ON_FOOT(player);
    let init_cfg = with_core(|c| {
        (
            c.engine.config.npc_initiative_enabled,
            c.engine.config.npc_initiative_min_arousal,
        )
    })
    .unwrap_or((true, 85.0));
    let (enabled, min_arousal) = init_cfg;

    if !enabled
        || ostim_in_scene(rt)
        || in_combat
        || wanted
        || player_in_veh
        || rt.held_npc.is_some()
        || rt.spark_npc_key.is_some()
    {
        if rt.approaching_npc.is_some() {
            cancel_approaching_npc(rt, 15.0, real_sec, Some("условия прерваны"), clock);
        }
        return;
    }

    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);

    if let Some(app_info) = rt.approaching_npc.as_ref().map(|a| (a.key, a.entity, a.sex, a.started_sec, a.last_task_sec)) {
        let (nk, ent, sex, started_sec, last_task_sec) = app_info;
        if !ent.valid()
            || !natives::ENTITY::DOES_ENTITY_EXIST(ent)
            || natives::ENTITY::IS_ENTITY_DEAD(ent)
            || natives::PED::IS_PED_DEAD_OR_DYING(ent, true)
            || !natives::PED::IS_PED_ON_FOOT(ent)
            || natives::PED::IS_PED_IN_ANY_VEHICLE(ent, true, false, false)
        {
            cancel_approaching_npc(rt, 30.0, real_sec, Some("NPC недоступен"), clock);
            return;
        }
        let npos = natives::ENTITY::GET_ENTITY_COORDS(ent, true);
        let d = dist3(ppos, npos);
        if d > 20.0 {
            cancel_approaching_npc(rt, 45.0, real_sec, Some("дистанция > 20м"), clock);
            return;
        }
        if (real_sec - started_sec) >= 22.0 {
            cancel_approaching_npc(rt, 45.0, real_sec, Some("таймаут 22с"), clock);
            return;
        }
        if d <= 3.5 {
            let stats = with_core(|c| {
                let hs = c.engine.get_state(ActorKey::Hero(rt.active_hero))?;
                if hs.is_adrenaline_paused() {
                    return None;
                }
                let ns = c.engine.get_state(nk)?;
                if ns.is_adrenaline_paused() || ns.in_afterglow() || ns.arousal < min_arousal {
                    return None;
                }
                let prof = c.engine.config.hero(rt.active_hero);
                let sex_w = match ns.meta.sex {
                    Sex::Male => prof.nearby_male_weight,
                    Sex::Female => prof.nearby_female_weight,
                    Sex::Other => 0.5,
                };
                if sex_w <= 0.01 {
                    return None;
                }
                Some((hs.arousal, ns.arousal, sex_w))
            })
            .flatten();
            rt.approaching_npc = None;
            set_cleanup_approach_ped(Entity::default());
            if let Some((ha, na, sex_w)) = stats {
                start_initiative_spark(rt, player, nk, ent, sex, ha, na, sex_w, real_sec, clock);
            } else {
                rt.initiative_cooldowns.insert(nk, real_sec + 30.0);
                release_ped_control(ent);
            }
            return;
        }
        if (real_sec - last_task_sec) >= 2.5 {
            natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent, true);
            natives::PED::SET_PED_KEEP_TASK(ent, true);
            natives::TASK::TASK_GO_TO_ENTITY(ent, player, -1, 2.0, 1.5);
            if let Some(ref mut a) = rt.approaching_npc {
                a.last_task_sec = real_sec;
            }
        }
        return;
    }

    if rt.menu_open || (real_sec - rt.last_initiative_scan_sec) < 2.0 {
        return;
    }
    rt.last_initiative_scan_sec = real_sec;
    rt.initiative_cooldowns.retain(|_, until| *until > real_sec);

    let hk = ActorKey::Hero(rt.active_hero);
    let picked = with_core(|c| {
        let hs = c.engine.get_state(hk)?;
        if hs.is_adrenaline_paused() {
            return None;
        }
        let prof = c.engine.config.hero(rt.active_hero);
        let mut best: Option<(Entity, ActorKey, Sex, f32, f32, f32, f32)> = None;
        for &(ent, nk, sex) in &rt.approach_candidates {
            if rt.npc_flirt.as_ref().is_some_and(|f| f.ent_a == ent || f.ent_b == ent || f.key_a == nk || f.key_b == nk) {
                continue;
            }
            if let Some(&cd_until) = rt.initiative_cooldowns.get(&nk) {
                if real_sec < cd_until {
                    continue;
                }
            }
            if !ent.valid() || !natives::ENTITY::DOES_ENTITY_EXIST(ent) || natives::ENTITY::IS_ENTITY_DEAD(ent) {
                continue;
            }
            if !natives::PED::IS_PED_ON_FOOT(ent) || natives::PED::IS_PED_IN_ANY_VEHICLE(ent, true, false, false) {
                continue;
            }
            let Some(ns) = c.engine.get_state(nk) else {
                continue;
            };
            if ns.is_adrenaline_paused() || ns.in_afterglow() || ns.arousal < min_arousal {
                continue;
            }
            let sex_w = match ns.meta.sex {
                Sex::Male => prof.nearby_male_weight,
                Sex::Female => prof.nearby_female_weight,
                Sex::Other => 0.5,
            };
            if sex_w <= 0.01 {
                continue;
            }
            let d = dist3(ppos, natives::ENTITY::GET_ENTITY_COORDS(ent, true));
            if d > 16.0 {
                continue;
            }
            if best.as_ref().is_none_or(|b| d < b.6) {
                best = Some((ent, nk, sex, hs.arousal, ns.arousal, sex_w, d));
            }
        }
        best
    })
    .flatten();

    let Some((ent, nk, sex, ha, na, sex_w, d)) = picked else {
        return;
    };

    if d <= 3.5 {
        start_initiative_spark(rt, player, nk, ent, sex, ha, na, sex_w, real_sec, clock);
        return;
    }

    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(ent);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent, true);
    natives::PED::SET_PED_KEEP_TASK(ent, true);
    natives::TASK::CLEAR_PED_TASKS(ent, true, false);
    natives::TASK::TASK_GO_TO_ENTITY(ent, player, -1, 2.0, 1.5);
    set_cleanup_approach_ped(ent);
    rt.approaching_npc = Some(ApproachingNpc {
        key: nk,
        entity: ent,
        sex,
        started_sec: real_sec,
        last_task_sec: real_sec,
    });
    push_log(
        rt,
        clock,
        format!("NPC ({}, {:.0}%) заметил вас ({:.1}м) и идёт к вам...", sex_label(sex, current_lang()), na, d),
    );
}

fn is_ped_busy_with_player(rt: &Runtime, ent: Entity, key: ActorKey) -> bool {
    rt.held_npc.as_ref().is_some_and(|h| h.entity == ent)
        || rt.spark_npc_entity == Some(ent)
        || rt.spark_npc_key == Some(key)
        || rt.approaching_npc.as_ref().is_some_and(|a| a.entity == ent || a.key == key)
        || rt.ostim_participants.contains(&key)
}

fn finish_npc_flirt(
    rt: &mut Runtime,
    cooldown_sec: f64,
    real_sec: f64,
    reason: Option<&str>,
    clock: &str,
) {
    let Some(fl) = rt.npc_flirt.take() else {
        return;
    };
    set_cleanup_flirt_peds(Entity::default(), Entity::default());
    rt.flirt_cooldowns.insert(fl.key_a, real_sec + cooldown_sec);
    rt.flirt_cooldowns.insert(fl.key_b, real_sec + cooldown_sec);
    if !is_ped_busy_with_player(rt, fl.ent_a, fl.key_a) {
        release_ped_control(fl.ent_a);
    }
    if !is_ped_busy_with_player(rt, fl.ent_b, fl.key_b) {
        release_ped_control(fl.ent_b);
    }
    if let Some(r) = reason {
        let l = current_lang();
        push_log(
            rt,
            clock,
            format!("Флирт NPC ({}+{}): {}", sex_label(fl.sex_a, l), sex_label(fl.sex_b, l), r),
        );
    }
}

fn tick_npc_flirt(
    rt: &mut Runtime,
    player: Entity,
    in_combat: bool,
    wanted: bool,
    real_sec: f64,
    dt_real: f32,
    clock: &str,
) {
    let enabled = with_core(|c| c.engine.config.npc_flirt_enabled).unwrap_or(true);
    if !enabled || ostim_in_scene(rt) || in_combat || wanted {
        if rt.npc_flirt.is_some() {
            finish_npc_flirt(rt, 45.0, real_sec, Some("прерван ситуацией"), clock);
        }
        return;
    }

    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);

    if let Some((key_a, ent_a, sex_a, key_b, ent_b, sex_b, phase, started_sec, phase_started_sec, flirt_dur, last_task_sec, last_aura_sec)) =
        rt.npc_flirt.as_ref().map(|f| {
            (
                f.key_a,
                f.ent_a,
                f.sex_a,
                f.key_b,
                f.ent_b,
                f.sex_b,
                f.phase,
                f.started_sec,
                f.phase_started_sec,
                f.flirt_duration_sec,
                f.last_task_sec,
                f.last_aura_sec,
            )
        })
    {
        if is_ped_busy_with_player(rt, ent_a, key_a) || is_ped_busy_with_player(rt, ent_b, key_b) {
            finish_npc_flirt(rt, 45.0, real_sec, Some("игрок вмешался"), clock);
            return;
        }
        let valid_ped = |e: Entity| -> bool {
            e.valid()
                && natives::ENTITY::DOES_ENTITY_EXIST(e)
                && !natives::ENTITY::IS_ENTITY_DEAD(e)
                && !natives::PED::IS_PED_DEAD_OR_DYING(e, true)
                && natives::PED::IS_PED_ON_FOOT(e)
                && !natives::PED::IS_PED_IN_ANY_VEHICLE(e, true, false, false)
                && !natives::PED::IS_PED_IN_COMBAT(e, Entity::default())
                && !natives::PED::IS_PED_FLEEING(e)
        };
        if !valid_ped(ent_a) || !valid_ped(ent_b) {
            finish_npc_flirt(rt, 60.0, real_sec, Some("один из NPC недоступен"), clock);
            return;
        }

        let pos_a = natives::ENTITY::GET_ENTITY_COORDS(ent_a, true);
        let pos_b = natives::ENTITY::GET_ENTITY_COORDS(ent_b, true);
        if dist3(ppos, pos_a) > 26.0 || dist3(ppos, pos_b) > 26.0 {
            finish_npc_flirt(rt, 90.0, real_sec, Some("ушли дальше 26м"), clock);
            return;
        }

        let pair_dist = dist3(pos_a, pos_b);

        match phase {
            NpcFlirtPhase::Approaching => {
                if (real_sec - started_sec) >= 16.0 {
                    finish_npc_flirt(rt, 60.0, real_sec, Some("не смогли сблизиться"), clock);
                    return;
                }
                if pair_dist <= 1.75 {
                    let seed = (key_a_hash(key_a) ^ key_a_hash(key_b)) ^ ((real_sec * 100.0) as u64);
                    let dur = 8.0 + 6.0 * (quick_rand01(seed) as f64);
                    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_a, true);
                    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_b, true);
                    natives::PED::SET_PED_KEEP_TASK(ent_a, true);
                    natives::PED::SET_PED_KEEP_TASK(ent_b, true);
                    natives::PED::SET_PED_CAN_HEAD_IK(ent_a, false);
                    natives::PED::SET_PED_CAN_HEAD_IK(ent_b, false);
                    natives::TASK::CLEAR_PED_TASKS(ent_a, true, false);
                    natives::TASK::CLEAR_PED_TASKS(ent_b, true, false);
                    let ms = (dur * 1000.0) as i32 + 500;
                    natives::TASK::TASK_STAND_STILL(ent_a, ms);
                    natives::TASK::TASK_STAND_STILL(ent_b, ms);
                    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(ent_a, pos_b, 2_000);
                    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(ent_b, pos_a, 2_000);
                    if let Some((yaw_a, _)) = head_yaw_deg(ent_a, pos_b, 55.0) {
                        unsafe { sys::pedBoneRotationSet(ent_a, BONE_SKEL_HEAD, yaw_a, 0.0, 0.0) };
                    }
                    if let Some((yaw_b, _)) = head_yaw_deg(ent_b, pos_a, 55.0) {
                        unsafe { sys::pedBoneRotationSet(ent_b, BONE_SKEL_HEAD, yaw_b, 0.0, 0.0) };
                    }
                    if let Some(ref mut f) = rt.npc_flirt {
                        f.phase = NpcFlirtPhase::Flirting;
                        f.phase_started_sec = real_sec;
                        f.flirt_duration_sec = dur;
                        f.last_task_sec = real_sec;
                        f.last_aura_sec = real_sec;
                    }
                    let l = current_lang();
                    push_log(
                        rt,
                        clock,
                        format!("NPC ({}+{}) начали флиртовать ({:.0}с)", sex_label(sex_a, l), sex_label(sex_b, l), dur),
                    );
                    return;
                }
                if (real_sec - last_task_sec) >= 2.0 {
                    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_a, true);
                    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_b, true);
                    natives::PED::SET_PED_KEEP_TASK(ent_a, true);
                    natives::PED::SET_PED_KEEP_TASK(ent_b, true);
                    natives::TASK::TASK_GO_TO_ENTITY(ent_a, ent_b, -1, 1.15, 1.35);
                    natives::TASK::TASK_STAND_STILL(ent_b, 2_500);
                    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(ent_b, pos_a, 2_000);
                    if let Some(ref mut f) = rt.npc_flirt {
                        f.last_task_sec = real_sec;
                    }
                }
            }
            NpcFlirtPhase::Flirting => {
                if (real_sec - phase_started_sec) >= flirt_dur {
                    let pair_arousal = with_core(|c| {
                        (
                            c.engine.get_state(key_a).map(|s| s.arousal).unwrap_or(0.0),
                            c.engine.get_state(key_b).map(|s| s.arousal).unwrap_or(0.0),
                        )
                    })
                    .unwrap_or((0.0, 0.0));
                    if pair_arousal.0 >= 85.0 && pair_arousal.1 >= 85.0 {
                        if ostim_bridge::can_start_background_scene() {
                            match ostim_bridge::start_background_scene(ent_a, ent_b, "", "pulse_arousal") {
                                Ok(cmd_id) => {
                                    let msg = format!("пик {:.0}%/{:.0}% -> OStim BG StartScene (#{cmd_id})", pair_arousal.0, pair_arousal.1);
                                    finish_npc_flirt(rt, 120.0, real_sec, Some(&msg), clock);
                                    return;
                                }
                                Err(err) => {
                                    let msg = format!("пик {:.0}%/{:.0}% -> OStim BG отказ ({err})", pair_arousal.0, pair_arousal.1);
                                    finish_npc_flirt(rt, 120.0, real_sec, Some(&msg), clock);
                                    return;
                                }
                            }
                        } else {
                            let caps = ostim_bridge::capabilities();
                            let msg = format!("завершён (пик {:.0}%/{:.0}%, OStim BG выкл: caps=0x{caps:X})", pair_arousal.0, pair_arousal.1);
                            finish_npc_flirt(rt, 90.0, real_sec, Some(&msg), clock);
                            return;
                        }
                    }
                    finish_npc_flirt(rt, 90.0, real_sec, Some("завершён"), clock);
                    return;
                }
                if pair_dist > 3.2 {
                    finish_npc_flirt(rt, 90.0, real_sec, Some("разошлись"), clock);
                    return;
                }
                if let Some((yaw_a, _)) = head_yaw_deg(ent_a, pos_b, 55.0) {
                    unsafe { sys::pedBoneRotationSet(ent_a, BONE_SKEL_HEAD, yaw_a, 0.0, 0.0) };
                }
                if let Some((yaw_b, _)) = head_yaw_deg(ent_b, pos_a, 55.0) {
                    unsafe { sys::pedBoneRotationSet(ent_b, BONE_SKEL_HEAD, yaw_b, 0.0, 0.0) };
                }
                if (real_sec - last_task_sec) >= 1.5 {
                    natives::TASK::TASK_STAND_STILL(ent_a, 2_000);
                    natives::TASK::TASK_STAND_STILL(ent_b, 2_000);
                    if head_yaw_deg(ent_a, pos_b, 180.0).is_some_and(|(_, off)| off > 15.0) {
                        natives::TASK::TASK_TURN_PED_TO_FACE_COORD(ent_a, pos_b, 1_500);
                    }
                    if head_yaw_deg(ent_b, pos_a, 180.0).is_some_and(|(_, off)| off > 15.0) {
                        natives::TASK::TASK_TURN_PED_TO_FACE_COORD(ent_b, pos_a, 1_500);
                    }
                    if let Some(ref mut f) = rt.npc_flirt {
                        f.last_task_sec = real_sec;
                    }
                }
                if (real_sec - last_aura_sec) >= 0.5 {
                    let step = (real_sec - last_aura_sec).clamp(0.1, 1.5) as f32;
                    let mid = Vector3::new(
                        (pos_a.x + pos_b.x) * 0.5,
                        (pos_a.y + pos_b.y) * 0.5,
                        (pos_a.z + pos_b.z) * 0.5,
                    );
                    let player_near = dist3(ppos, mid) <= 7.0;
                    let hk = ActorKey::Hero(rt.active_hero);
                    with_core_mut(|c| {
                        c.engine.mod_external(key_a, 2.2 * step, real_sec);
                        c.engine.mod_external(key_b, 2.2 * step, real_sec);
                        if player_near {
                            c.engine.mod_external(hk, 1.5 * step, real_sec);
                        }
                    });
                    if let Some(ref mut f) = rt.npc_flirt {
                        f.last_aura_sec = real_sec;
                    }
                } else {
                    let _ = dt_real;
                }
            }
        }
        return;
    }

    if rt.menu_open || (real_sec - rt.last_flirt_scan_sec) < 3.5 {
        return;
    }
    rt.last_flirt_scan_sec = real_sec;
    rt.flirt_cooldowns.retain(|_, until| *until > real_sec);

    if rt.flirt_candidates.len() < 2 {
        return;
    }

    let pool: Vec<(Entity, ActorKey, Sex, Vector3, f32)> = with_core(|c| {
        let mut out = Vec::new();
        for &(ent, nk, sex) in &rt.flirt_candidates {
            if is_ped_busy_with_player(rt, ent, nk) {
                continue;
            }
            if rt.flirt_cooldowns.get(&nk).is_some_and(|&u| real_sec < u) {
                continue;
            }
            if !ent.valid()
                || !natives::ENTITY::DOES_ENTITY_EXIST(ent)
                || natives::ENTITY::IS_ENTITY_DEAD(ent)
                || natives::PED::IS_PED_DEAD_OR_DYING(ent, true)
                || !natives::PED::IS_PED_ON_FOOT(ent)
                || natives::PED::IS_PED_IN_ANY_VEHICLE(ent, true, false, false)
                || natives::PED::IS_PED_IN_COMBAT(ent, Entity::default())
                || natives::PED::IS_PED_FLEEING(ent)
            {
                continue;
            }
            let Some(st) = c.engine.get_state(nk) else {
                continue;
            };
            if st.is_adrenaline_paused() || st.in_afterglow() || st.arousal < 45.0 {
                continue;
            }
            let pos = natives::ENTITY::GET_ENTITY_COORDS(ent, true);
            out.push((ent, nk, sex, pos, st.arousal));
        }
        out
    })
    .unwrap_or_default();

    let mut best_pair: Option<(usize, usize, f32)> = None;
    for i in 0..pool.len() {
        for j in (i + 1)..pool.len() {
            let a_val = pool[i].4;
            let b_val = pool[j].4;
            let ok = (a_val >= 70.0 && b_val >= 45.0)
                || (b_val >= 70.0 && a_val >= 45.0)
                || (a_val >= 60.0 && b_val >= 60.0);
            if !ok {
                continue;
            }
            let d = dist3(pool[i].3, pool[j].3);
            if d > 16.0 {
                continue;
            }
            let score = (a_val + b_val) - d * 1.5;
            if best_pair.is_none_or(|b| score > b.2) {
                best_pair = Some((i, j, score));
            }
        }
    }

    let Some((ia, ib, _)) = best_pair else {
        return;
    };
    let (mut ent_a, mut key_a, mut sex_a, mut pos_a, a_ar) = pool[ia];
    let (mut ent_b, mut key_b, mut sex_b, mut pos_b, b_ar) = pool[ib];
    if b_ar > a_ar {
        std::mem::swap(&mut ent_a, &mut ent_b);
        std::mem::swap(&mut key_a, &mut key_b);
        std::mem::swap(&mut sex_a, &mut sex_b);
        std::mem::swap(&mut pos_a, &mut pos_b);
    }

    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(ent_a);
    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(ent_b);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_a, true);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(ent_b, true);
    natives::PED::SET_PED_KEEP_TASK(ent_a, true);
    natives::PED::SET_PED_KEEP_TASK(ent_b, true);
    natives::TASK::CLEAR_PED_TASKS(ent_a, true, false);
    natives::TASK::CLEAR_PED_TASKS(ent_b, true, false);
    natives::TASK::TASK_GO_TO_ENTITY(ent_a, ent_b, -1, 1.15, 1.35);
    natives::TASK::TASK_STAND_STILL(ent_b, 2_500);
    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(ent_b, pos_a, 2_000);
    set_cleanup_flirt_peds(ent_a, ent_b);

    rt.npc_flirt = Some(NpcFlirt {
        key_a,
        ent_a,
        sex_a,
        key_b,
        ent_b,
        sex_b,
        phase: NpcFlirtPhase::Approaching,
        started_sec: real_sec,
        phase_started_sec: real_sec,
        flirt_duration_sec: 10.0,
        last_task_sec: real_sec,
        last_aura_sec: real_sec,
    });
    push_log(
        rt,
        clock,
        format!(
            "Флирт NPC: {} ({:.0}%) идёт к {} ({:.0}%)",
            sex_label(sex_a, current_lang()),
            a_ar.max(b_ar),
            sex_label(sex_b, current_lang()),
            a_ar.min(b_ar)
        ),
    );
}

fn key_a_hash(k: ActorKey) -> u64 {
    match k {
        ActorKey::Hero(HeroId::Lucia) => 0x1111_2222_3333_4444,
        ActorKey::Hero(HeroId::Jason) => 0x5555_6666_7777_8888,
        ActorKey::Npc(id) => id,
    }
}

fn try_approach_npc(
    rt: &mut Runtime,
    npc_ent: Entity,
    nk: ActorKey,
    npc_sex: Sex,
    real_sec: f64,
    clock: &str,
    source: &str,
) {
    let lang = current_lang();
    if let Some(&until) = rt.approach_cooldowns.get(&nk) {
        if real_sec < until {
            let left = (until - real_sec).ceil();
            let msg = match lang {
                Language::Ru => format!("Недавно отказ — подожди {left:.0}с"),
                Language::En => format!("Recently declined — wait {left:.0}s"),
            };
            notify(&msg);
            rt.last_approach_msg = Some((msg, false, real_sec + 3.0));
            return;
        }
    }
    let sex_s = sex_label(npc_sex, lang);
    let Some(chance) = with_core(|c| c.engine.evaluate_approach_chance(rt.active_hero, nk, rt.last_zone)).flatten() else {
        let msg = match lang {
            Language::Ru => "Сейчас не до подкатов (бой/розыск)".to_string(),
            Language::En => "Not now (combat/wanted)".to_string(),
        };
        notify(&msg);
        push_log(rt, clock, format!("Подкат [{source}] ({sex_s}) -> отказ (адреналин)"));
        rt.last_approach_msg = Some((msg, false, real_sec + 3.5));
        return;
    };
    let roll = quick_rand01((real_sec * 1000.0) as u64 ^ entity_key_u64(npc_ent) ^ 0x4A);
    let accepted = roll < chance;
    if accepted {
        let msg = match lang {
            Language::Ru => format!("Согласие ({sex_s})! Шанс {:.0}% — открываю OStimGTA", chance * 100.0),
            Language::En => format!("Accepted ({sex_s})! {:.0}% — starting OStimGTA", chance * 100.0),
        };
        notify(&msg);
        push_log(
            rt,
            clock,
            format!("Подкат [{source}] ({sex_s}) -> ДА! ({:.0}%, бросок {:.0}%)", chance * 100.0, roll * 100.0),
        );
        emit_event(
            "pulse:approach_result",
            &format!(r#"{{"accepted":true,"chance":{:.2},"roll":{:.2}}}"#, chance, roll),
        );
        hold_npc_for_ostim(rt, npc_ent, real_sec, clock, source);
        dismiss_spark(rt, real_sec, true);
        let ok_banner = match lang {
            Language::Ru => "Согласие! Запускаю OStimGTA...".to_string(),
            Language::En => "Accepted! Starting OStimGTA...".to_string(),
        };
        rt.last_approach_msg = Some((ok_banner, true, real_sec + 4.0));
        rt.pending_ostim_start = Some(npc_ent);
    } else {
        rt.approach_cooldowns.insert(nk, real_sec + 60.0);
        let msg = match lang {
            Language::Ru => format!("Отказ ({sex_s}). Шанс был {:.0}%", chance * 100.0),
            Language::En => format!("Declined ({sex_s}). Chance was {:.0}%", chance * 100.0),
        };
        notify(&msg);
        push_log(
            rt,
            clock,
            format!("Подкат [{source}] ({sex_s}) -> ОТКАЗ ({:.0}%, бросок {:.0}%)", chance * 100.0, roll * 100.0),
        );
        emit_event(
            "pulse:approach_result",
            &format!(r#"{{"accepted":false,"chance":{:.2},"roll":{:.2}}}"#, chance, roll),
        );
        rt.last_approach_msg = Some((msg, false, real_sec + 4.0));
    }
}

pub(crate) fn is_gameplay_hud_visible() -> bool {
    let mut known: u32 = 0;
    let state = unsafe { sys::gameState(&mut known) };
    if (state & VH_STATE_BLOCK_HUD_MASK) != 0 {
        return false;
    }
    if natives::CAM::IS_SCREEN_FADED_OUT() || natives::CAM::IS_SCREEN_FADING_OUT() {
        return false;
    }
    let player = natives::PLAYER::PLAYER_PED_ID();
    if !player.valid() || natives::ENTITY::IS_ENTITY_DEAD(player) {
        return false;
    }
    true
}

fn clear_vanilla_prompt(rt: &mut Runtime) {
    if rt.vanilla_prompt_handle != 0 {
        unsafe { sys::hudPromptDelete(rt.vanilla_prompt_handle) };
        rt.vanilla_prompt_handle = 0;
        rt.vanilla_prompt_label.clear();
        if let Some(mtx) = CLEANUP_STATE.get() {
            if let Ok(mut ch) = mtx.lock() {
                ch.vanilla_prompt_handle = 0;
            }
        }
    }
    rt.vanilla_prompt_target = None;
}

fn get_vanilla_interaction_target(player: Entity, ppos: Vector3) -> Option<(Entity, ActorKey, Sex, f32)> {
    let player_idx = natives::PLAYER::GET_PLAYER_INDEX();
    if natives::WEAPON::IS_PED_ARMED(player, 7) || natives::PLAYER::IS_PLAYER_FREE_AIMING(player_idx) {
        return None;
    }
    let mut target = Entity::default();
    let got = natives::PLAYER::GET_PLAYER_INTERACTION_TARGET_ENTITY(
        player_idx,
        &mut target as *mut Entity as u64,
        true,
        true,
    );
    if !got || !target.valid() {
        target = Entity::default();
        let got2 = natives::PLAYER::GET_PLAYER_TARGET_ENTITY(
            player_idx,
            &mut target as *mut Entity as u64,
        );
        if !got2 || !target.valid() {
            return None;
        }
    }
    if target == player || !natives::ENTITY::DOES_ENTITY_EXIST(target) {
        return None;
    }
    if natives::ENTITY::IS_ENTITY_DEAD(target)
        || natives::PED::IS_PED_DEAD_OR_DYING(target, true)
        || !natives::PED::IS_PED_HUMAN(target)
    {
        return None;
    }
    let pos = natives::ENTITY::GET_ENTITY_COORDS(target, true);
    let d = dist3(ppos, pos);
    if d > 6.0 {
        return None;
    }
    let sex = if natives::PED::IS_PED_MALE(target) {
        Sex::Male
    } else {
        Sex::Female
    };
    let key = ActorKey::Npc(entity_key_u64(target));
    Some((target, key, sex, d))
}

fn tick_vanilla_approach_prompt(
    rt: &mut Runtime,
    player: Entity,
    ctx: &WorldContext,
    in_combat: bool,
    wanted: bool,
    real_sec: f64,
    clock: &str,
) {
    if rt.menu_open
        || ostim_in_scene(rt)
        || in_combat
        || wanted
        || !is_gameplay_hud_visible()
        || rt.spark_npc_key.is_some()
        || rt.held_npc.is_some()
    {
        clear_vanilla_prompt(rt);
        return;
    }

    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let Some((target, nk, sex, _dist)) = get_vanilla_interaction_target(player, ppos) else {
        clear_vanilla_prompt(rt);
        return;
    };

    // Гарантируем, что сфокусированный NPC зарегистрирован в ядре до расчёта шанса
    let id = entity_key_u64(target);
    let chance = with_core_mut(|c| {
        c.engine.ensure_npc(id, ActorMeta::adult_human(sex), ctx);
        c.engine.evaluate_approach_chance(rt.active_hero, nk, rt.last_zone)
    })
    .flatten();

    let Some(chance_val) = chance else {
        clear_vanilla_prompt(rt);
        return;
    };

    // На кулдауне кнопку не показываем, чтобы не засорять ванильное меню
    if let Some(&until) = rt.approach_cooldowns.get(&nk) {
        if real_sec < until {
            clear_vanilla_prompt(rt);
            return;
        }
    }

    rt.vanilla_prompt_target = Some((target, nk, sex));
    let lang = current_lang();
    let pct_bucket = ((chance_val * 100.0) / 5.0).round() as i32 * 5;
    let label = match lang {
        Language::Ru => format!("Подкатить ({pct_bucket}%)"),
        Language::En => format!("Approach ({pct_bucket}%)"),
    };

    if rt.vanilla_prompt_handle != 0 && unsafe { sys::hudPromptShown(rt.vanilla_prompt_handle) } == 0 {
        rt.vanilla_prompt_handle = 0;
        rt.vanilla_prompt_label.clear();
    }

    if rt.vanilla_prompt_handle == 0 || rt.vanilla_prompt_label != label {
        if rt.vanilla_prompt_handle != 0 {
            unsafe { sys::hudPromptDelete(rt.vanilla_prompt_handle) };
            rt.vanilla_prompt_handle = 0;
        }
        let c_label = cstr(&label);
        let h = unsafe { sys::hudPromptFor(c_label.as_ptr(), INPUT_CONTEXT_Y) };
        if h != 0 {
            rt.vanilla_prompt_handle = h;
            rt.vanilla_prompt_label = label;
            if let Some(mtx) = CLEANUP_STATE.get() {
                if let Ok(mut ch) = mtx.lock() {
                    ch.vanilla_prompt_handle = h;
                }
            }
        }
        return;
    }

    if unsafe { sys::hudPromptPressed(rt.vanilla_prompt_handle) } != 0 {
        clear_vanilla_prompt(rt);
        try_approach_npc(rt, target, nk, sex, real_sec, clock, "ПКМ");
    }
}

fn check_mutual_spark(rt: &mut Runtime, player: Entity, clock: &str, real_sec: f64) {
    if rt.menu_open
        || ostim_in_scene(rt)
        || rt.held_npc.is_some()
        || rt.spark_npc_key.is_some()
        || rt.approaching_npc.is_some()
    {
        return;
    }
    if natives::ENTITY::GET_ENTITY_SPEED(player) > 4.5 {
        return;
    }
    if real_sec - rt.last_mutual_check_sec < 12.0 {
        return;
    }
    let Some(nk) = rt.focus_npc.key else {
        return;
    };
    let npc_ent = rt.focus_npc.entity;
    if rt.focus_npc.distance > 8.5 || !npc_ent.valid() {
        return;
    }
    let hk = ActorKey::Hero(rt.active_hero);
    let spark_check = with_core(|c| {
        if !c.engine.config.mutual_enabled {
            return None;
        }
        let hs = c.engine.get_state(hk)?;
        if hs.is_adrenaline_paused() || (hs.in_afterglow() && hs.arousal < 50.0) {
            return None;
        }
        let ns = c.engine.get_state(nk)?;
        if ns.is_adrenaline_paused() || (ns.in_afterglow() && ns.arousal < 65.0) {
            return None;
        }
        if hs.arousal < 50.0 || ns.arousal < 50.0 {
            return None;
        }
        let prof = c.engine.config.hero(rt.active_hero);
        let sex_w = match ns.meta.sex {
            Sex::Male => prof.nearby_male_weight,
            Sex::Female => prof.nearby_female_weight,
            Sex::Other => 0.5,
        };
        if sex_w <= 0.01 {
            return None;
        }
        Some((hs.arousal, ns.arousal, ns.meta.sex, sex_w, c.engine.config.mutual_chance))
    })
    .flatten();
    let Some((hero_arousal, npc_arousal, npc_sex, sex_w, mutual_chance)) = spark_check else {
        return;
    };

    rt.last_mutual_check_sec = real_sec;
    let seed = (real_sec * 1000.0) as u64 ^ entity_key_u64(npc_ent);
    if quick_rand01(seed) >= mutual_chance {
        return;
    }

    let h_boost = (5.0 * sex_w).clamp(1.5, 10.0);
    with_core_mut(|c| {
        c.engine.mod_external(hk, h_boost, real_sec);
        c.engine.mod_external(nk, 5.0, real_sec);
        c.state_dirty = true;
    });
    rt.spark_npc_key = Some(nk);
    rt.spark_npc_entity = Some(npc_ent);
    rt.spark_npc_sex = npc_sex;
    rt.spark_until_sec = real_sec + 12.0;
    rt.spark_last_turn_sec = real_sec;
    rt.spark_is_initiative = false;

    // Взаимное внимание при инициации искры: оба останавливаются/разворачиваются друг к другу и держат взгляд
    let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
    let npos = natives::ENTITY::GET_ENTITY_COORDS(npc_ent, true);
    natives::PED::SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT(npc_ent);
    natives::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(npc_ent, true);
    natives::PED::SET_PED_KEEP_TASK(npc_ent, true);
    natives::PED::SET_PED_CAN_HEAD_IK(npc_ent, false);
    natives::TASK::TASK_CLEAR_LOOK_AT(npc_ent);
    natives::TASK::CLEAR_PED_TASKS(npc_ent, true, false);
    natives::TASK::TASK_STAND_STILL(npc_ent, 12_000);
    natives::TASK::TASK_TURN_PED_TO_FACE_COORD(npc_ent, ppos, 12_000);

    if natives::PED::IS_PED_STOPPED(player) || natives::ENTITY::GET_ENTITY_SPEED(player) < 0.25 {
        natives::TASK::TASK_TURN_PED_TO_FACE_COORD(player, npos, 1_500);
    }
    apply_mutual_head_focus(rt, player, npc_ent, real_sec);

    let msg = format!(
        "Искра! Взаимный интерес ({}, {:.0}% <-> {:.0}%)",
        sex_label(npc_sex, current_lang()),
        hero_arousal,
        npc_arousal
    );
    notify(&msg);
    push_log(rt, clock, msg);
    emit_event(
        "pulse:mutual_spark",
        &format!(
            r#"{{"hero":"{:?}","hero_arousal":{:.1},"npc_arousal":{:.1},"source":"mutual"}}"#,
            rt.active_hero, hero_arousal, npc_arousal
        ),
    );
}

fn maybe_schedule_auto_exit(rt: &mut Runtime, key: ActorKey, real_sec: f64, clock: &str) {
    if key != ActorKey::Hero(rt.active_hero) || rt.pending_auto_exit_at.is_some() {
        return;
    }
    let Some((enabled, end_mult)) = with_core(|c| {
        (
            c.engine.config.auto_exit_scene_on_limit,
            c.engine.config.hero(rt.active_hero).endurance_mult,
        )
    }) else {
        return;
    };
    if !enabled {
        return;
    }
    rt.ostim_hero_climaxes = rt.ostim_hero_climaxes.saturating_add(1);
    let limit = ((end_mult * 1.15).round() as u32).clamp(1, 3);
    if rt.ostim_hero_climaxes >= limit {
        rt.pending_auto_exit_at = Some(real_sec + 3.2);
        let msg = format!(
            "Предел выносливости ({}/{}) — выход из сцены через 3с",
            rt.ostim_hero_climaxes, limit
        );
        notify(&msg);
        push_log(rt, clock, msg);
    } else {
        push_log(
            rt,
            clock,
            format!(
                "Выносливость: разрядка {}/{} — можно продолжать!",
                rt.ostim_hero_climaxes, limit
            ),
        );
    }
}

fn resolve_ostim_actor_key(rt: &Runtime, entity: Option<Entity>, is_player: bool) -> Option<ActorKey> {
    if is_player {
        return Some(ActorKey::Hero(rt.active_hero));
    }
    if let Some(ent) = entity {
        if ent.valid() {
            return Some(ActorKey::Npc(entity_key_u64(ent)));
        }
    }
    rt.ostim_partner_key
}

fn poll_ostim_api(rt: &mut Runtime, now_game_min: f64, real_sec: f64, clock: &str) {
    if !ostim_bridge::is_connected() && (real_sec - rt.last_ostim_probe_sec) >= 1.5 {
        rt.last_ostim_probe_sec = real_sec;
        match ostim_bridge::try_connect() {
            Ok(true) => {
                rt.ostim_api_connected = true;
                let caps = ostim_bridge::capabilities();
                push_log(rt, clock, format!("OStimGTA C-ABI подключён (caps=0x{caps:X})"));
                if let Some(active_json) = ostim_bridge::get_active_scenes_json() {
                    if active_json.contains("\"sceneId\"") {
                        rt.ostim_scene_active = true;
                        rt.ostim_scene_start_sec.get_or_insert(real_sec);
                        dismiss_spark(rt, real_sec, true);
                        push_log(rt, clock, "OStimGTA: обнаружена уже активная сцена".into());
                    }
                }
            }
            Ok(false) => {
                rt.ostim_api_connected = false;
            }
            Err(err) => {
                rt.ostim_api_connected = false;
                push_log(rt, clock, err);
            }
        }
    }

    if !ostim_bridge::is_connected() {
        rt.ostim_api_connected = false;
        return;
    }

    for raw in ostim_bridge::drain_raw_events() {
        if raw.contains("\"actor.climax")
            || raw.contains("\"actor.afterglow")
            || raw.contains("\"scene.started\"")
            || raw.contains("\"scene.ended\"")
        {
            let short = if raw.len() > 260 { &raw[..260] } else { &raw };
            log_line(&format!("[{clock}] OStimEv raw: {short}"));
        }
        let Some(ev) = ostim_bridge::parse_event(&raw) else {
            continue;
        };
        match ev {
            OStimEvent::FrameworkReady => {
                push_log(rt, clock, "OStimGTA: framework.ready".into());
            }
            OStimEvent::FrameworkShutdown => {
                rt.ostim_api_connected = false;
                rt.ostim_scene_active = false;
                rt.ostim_scene_id = None;
                rt.ostim_scene_start_sec = None;
                rt.ostim_hero_climaxes = 0;
                rt.pending_auto_exit_at = None;
                release_held_npc(rt, "OStimGTA shutdown", clock);
                push_log(rt, clock, "OStimGTA: framework.shutdown -> мост отключён".into());
            }
            OStimEvent::CommandCompleted { command_id, op, ok, scene_id, error_code } => {
                if command_id == rt.ostim_pending_cmd_id {
                    rt.ostim_pending_cmd_id = 0;
                    if !ok {
                        release_held_npc(rt, "OStimGTA отказ StartScene", clock);
                        let msg = format!("OStimGTA отказ ({error_code})");
                        notify(&msg);
                        push_log(rt, clock, format!("OStimGTA cmd#{command_id} ({op}) FAIL: {error_code}"));
                    } else if !scene_id.is_empty() {
                        rt.ostim_scene_id = Some(scene_id);
                    }
                }
            }
            OStimEvent::SceneStarted { scene_id, origin, participants } => {
                rt.ostim_scene_active = true;
                rt.ostim_scene_id = Some(scene_id.clone());
                rt.ostim_scene_start_sec = Some(real_sec);
                rt.ostim_any_climax_in_scene = false;
                rt.ostim_hero_climaxes = 0;
                rt.pending_auto_exit_at = None;
                rt.ostim_climax_times.clear();
                rt.ostim_participants.clear();
                rt.ostim_participants.push(ActorKey::Hero(rt.active_hero));

                let player_ent = natives::PLAYER::PLAYER_PED_ID();
                let mut ents = participants;
                if ents.is_empty() {
                    if let Some(pjson) = ostim_bridge::get_scene_participants_json(&scene_id) {
                        ents = ostim_bridge::extract_hex32_entities(&pjson);
                    }
                }
                for e in ents {
                    if player_ent.valid() && e == player_ent {
                        continue;
                    }
                    let k = ActorKey::Npc(entity_key_u64(e));
                    if !rt.ostim_participants.contains(&k) {
                        rt.ostim_participants.push(k);
                        if rt.ostim_partner_key.is_none() {
                            rt.ostim_partner_key = Some(k);
                        }
                    }
                }
                cancel_approaching_npc(rt, 15.0, real_sec, None, clock);
                dismiss_spark(rt, real_sec, true);
                rt.last_approach_msg = None;
                if let Some(ref mut h) = rt.held_npc {
                    h.scene_started = true;
                }
                push_log(rt, clock, format!("OStimGTA: сцена начата ({origin}, уч={})", rt.ostim_participants.len()));
            }
            OStimEvent::ActorExcitementChanged { entity, is_player, excitement, rising, .. } => {
                if !rt.ostim_scene_active || !rising {
                    continue;
                }
                let Some(key) = resolve_ostim_actor_key(rt, entity, is_player) else {
                    continue;
                };
                // В состоянии пика (>=90% или нетерпение) подтягивание в сцене быстрее и до 100%.
                with_core_mut(|c| {
                    if let Some(st) = c.engine.get_state(key) {
                        let in_peak = st.arousal >= 90.0 || st.peak_impatience_sec > 5.0;
                        let target_cap = if in_peak { 100.0 } else { 98.0 };
                        let mult = if in_peak { 1.0 } else { 0.92 };
                        let step_cap = if in_peak { 20.0 } else { 12.0 };
                        let target = (excitement * mult).clamp(0.0, target_cap);
                        if target > st.arousal + 1.5 {
                            let next = st.arousal + (target - st.arousal).min(step_cap);
                            c.engine.set(key, next, real_sec);
                            c.state_dirty = true;
                        }
                    }
                });
            }
            OStimEvent::ActorClimaxStarted { entity, is_player, count, .. } => {
                let Some(key) = resolve_ostim_actor_key(rt, entity, is_player) else {
                    continue;
                };
                let last_t = rt.ostim_climax_times.get(&key).copied().unwrap_or(-99.0);
                if (real_sec - last_t) < 4.0 {
                    continue;
                }
                rt.ostim_climax_times.insert(key, real_sec);
                rt.ostim_any_climax_in_scene = true;

                let dur_sec = rt
                    .ostim_scene_start_sec
                    .map(|s| (real_sec - s).max(1.0))
                    .unwrap_or(45.0);
                let base_int = (dur_sec / 65.0).clamp(0.75, 1.8) as f32;
                let int_final = (base_int * (1.0 + (count.saturating_sub(1) as f32) * 0.25)).clamp(0.6, 2.2);
                let tag = format!("OStimGTA оргазм #{count}");
                release_single_ostim_actor(rt, key, int_final, now_game_min, real_sec, clock, &tag);
                rt.last_ostim_rel_sec = real_sec;
                maybe_schedule_auto_exit(rt, key, real_sec, clock);
            }
            OStimEvent::ActorClimaxEnded { entity, is_player, count, .. } => {
                let Some(key) = resolve_ostim_actor_key(rt, entity, is_player) else {
                    continue;
                };
                if rt.ostim_climax_times.contains_key(&key) {
                    continue;
                }
                rt.ostim_climax_times.insert(key, real_sec);
                rt.ostim_any_climax_in_scene = true;
                let dur_sec = rt
                    .ostim_scene_start_sec
                    .map(|s| (real_sec - s).max(1.0))
                    .unwrap_or(45.0);
                let int_final = ((dur_sec / 65.0).clamp(0.75, 1.8) as f32 * (1.0 + (count.saturating_sub(1) as f32) * 0.25)).clamp(0.6, 2.2);
                let tag = format!("OStimGTA оргазм(конец) #{count}");
                release_single_ostim_actor(rt, key, int_final, now_game_min, real_sec, clock, &tag);
                rt.last_ostim_rel_sec = real_sec;
                maybe_schedule_auto_exit(rt, key, real_sec, clock);
            }
            OStimEvent::ActorAfterglowStarted { entity, is_player, .. } => {
                let Some(key) = resolve_ostim_actor_key(rt, entity, is_player) else {
                    continue;
                };
                if rt.ostim_climax_times.contains_key(&key) {
                    continue;
                }
                rt.ostim_climax_times.insert(key, real_sec);
                rt.ostim_any_climax_in_scene = true;
                let dur_sec = rt
                    .ostim_scene_start_sec
                    .map(|s| (real_sec - s).max(1.0))
                    .unwrap_or(45.0);
                let int_final = (dur_sec / 70.0).clamp(0.65, 1.6) as f32;
                release_single_ostim_actor(rt, key, int_final, now_game_min, real_sec, clock, "OStimGTA afterglow");
                rt.last_ostim_rel_sec = real_sec;
                maybe_schedule_auto_exit(rt, key, real_sec, clock);
            }
            OStimEvent::ActorLeft { entity, is_player, .. } => {
                if !is_player {
                    if let Some(ent) = entity {
                        let k = ActorKey::Npc(entity_key_u64(ent));
                        rt.ostim_participants.retain(|x| *x != k);
                    }
                }
            }
            OStimEvent::SceneEnded { .. } => {
                let dur_sec = rt
                    .ostim_scene_start_sec
                    .take()
                    .map(|s| (real_sec - s).max(0.0))
                    .unwrap_or(0.0);
                let had_climax = rt.ostim_any_climax_in_scene;
                rt.ostim_scene_active = false;
                rt.ostim_scene_id = None;
                rt.ostim_any_climax_in_scene = false;
                rt.ostim_hero_climaxes = 0;
                rt.pending_auto_exit_at = None;
                dismiss_spark(rt, real_sec, false);
                let released_ent = release_held_npc(rt, "OStimGTA scene.ended", clock);
                if !had_climax && dur_sec >= 25.0 && (real_sec - rt.last_ostim_rel_sec) >= 8.0 {
                    // Мягкое снятие напряжения при долгой сцене без зафиксированного оргазма.
                    let soft_int = (dur_sec / 180.0).clamp(0.30, 0.55) as f32;
                    release_ostim_actors(
                        rt,
                        released_ent,
                        soft_int,
                        now_game_min,
                        real_sec,
                        clock,
                        "OStimGTA сцена(без оргазма)",
                    );
                    rt.last_ostim_rel_sec = real_sec;
                    push_log(
                        rt,
                        clock,
                        format!("OStimGTA: сцена завершена без оргазма ({dur_sec:.0}с) -> снято напряжение (int={soft_int:.2})"),
                    );
                } else if !had_climax {
                    push_log(
                        rt,
                        clock,
                        format!("OStimGTA: короткая сцена без оргазма ({dur_sec:.0}с, состояние сохранено)"),
                    );
                } else {
                    push_log(rt, clock, "OStimGTA: сцена завершена".into());
                }
                rt.ostim_partner_key = None;
                rt.ostim_participants.clear();
                rt.ostim_climax_times.clear();
                with_core_mut(|c| {
                    if c.state_dirty {
                        persistence::save_state(&rt.state_path, &c.engine, c.active_hero, now_game_min);
                        c.state_dirty = false;
                    }
                });
            }
        }
    }
}
fn poll_ostim_log(rt: &mut Runtime, now_game_min: f64, real_sec: f64, clock: &str) {
    let Ok(meta) = std::fs::metadata(&rt.vh_log_path) else {
        return;
    };
    let len = meta.len();
    if len < rt.vh_log_offset {
        rt.vh_log_offset = 0;
    }
    if len == rt.vh_log_offset {
        return;
    }
    let Ok(mut f) = std::fs::File::open(&rt.vh_log_path) else {
        return;
    };
    if f.seek(SeekFrom::Start(rt.vh_log_offset)).is_err() {
        return;
    }
    let to_read = (len - rt.vh_log_offset).min(32 * 1024) as usize;
    let mut buf = vec![0u8; to_read];
    if let Ok(n) = f.read(&mut buf) {
        rt.vh_log_offset += n as u64;
        let text = String::from_utf8_lossy(&buf[..n]);
        for line in text.lines() {
            if !line.contains("[OStimGTA]") {
                continue;
            }
            if line.contains("scene=1") || line.contains("FrameSync:") {
                if rt.ostim_scene_start_sec.is_none() {
                    rt.ostim_scene_start_sec = Some(real_sec);
                    if rt.ostim_partner_key.is_none() {
                        rt.ostim_partner_key = rt
                            .held_npc
                            .as_ref()
                            .map(|h| ActorKey::Npc(entity_key_u64(h.entity)))
                            .or_else(|| {
                                if rt.focus_npc.distance <= 5.0 {
                                    rt.focus_npc.key
                                } else {
                                    None
                                }
                            });
                    }
                    cancel_approaching_npc(rt, 15.0, real_sec, None, clock);
                    dismiss_spark(rt, real_sec, true);
                    rt.last_approach_msg = None;
                }
                if let Some(ref mut h) = rt.held_npc {
                    h.scene_started = true;
                }
            }
            if line.contains("NoDirt: scene end") || line.contains("MetaPed redress:") {
                dismiss_spark(rt, real_sec, false);
                let released_ent = release_held_npc(rt, "OStimGTA финал", clock);
                if real_sec - rt.last_ostim_rel_sec >= 8.0 {
                    let dur_sec = rt
                        .ostim_scene_start_sec
                        .take()
                        .map(|s| (real_sec - s).max(1.0))
                        .unwrap_or(60.0);
                    let intensity = (dur_sec / 60.0).clamp(0.55, 2.0) as f32;
                    release_ostim_actors(
                        rt,
                        released_ent,
                        intensity,
                        now_game_min,
                        real_sec,
                        clock,
                        "OStimGTA финал",
                    );
                    rt.last_ostim_rel_sec = real_sec;
                    push_log(
                        rt,
                        clock,
                        format!("OStimGTA финал ({:.0}с, int={:.2}) -> авто-разрядка!", dur_sec, intensity),
                    );
                }
            }
        }
    }
}

fn scan_nearby(rt: &mut Runtime, player: Entity, ppos: Vector3, ctx: &WorldContext) {
    let mut ents = [Entity::default(); 128];
    let total = match try_world_get_near(&ppos, 25.0, &mut ents) {
        Some(n) if n >= 0 => n,
        _ => unsafe { sys::worldGetAll(0, ents.as_mut_ptr(), ents.len() as i32) },
    };
    rt.last_ped_count = total;
    rt.nearby_cache.clear();
    rt.overhead_entities.clear();
    rt.approach_candidates.clear();
    rt.flirt_candidates.clear();

    let mut best_dist = f32::MAX;
    let mut best = FocusNpcInfo::default();

    if total <= 0 {
        rt.focus_npc = best;
        return;
    }

    let n = (total as usize).min(ents.len());
    for ent in ents.iter().copied().take(n) {
        if !ent.valid() || ent == player {
            continue;
        }
        if natives::ENTITY::IS_ENTITY_DEAD(ent) || natives::PED::IS_PED_DEAD_OR_DYING(ent, true) {
            continue;
        }
        if !natives::PED::IS_PED_HUMAN(ent) {
            continue;
        }
        let pos = natives::ENTITY::GET_ENTITY_COORDS(ent, true);
        let d = dist3(ppos, pos);
        if d > 25.0 {
            continue;
        }
        let sex = if natives::PED::IS_PED_MALE(ent) { Sex::Male } else { Sex::Female };
        let meta = ActorMeta::adult_human(sex);
        let id = entity_key_u64(ent);
        let key = ActorKey::Npc(id);
        let age = with_core_mut(|c| {
            c.engine.ensure_npc(id, meta, ctx);
            c.engine.get_state(key).map(|s| s.meta.age).unwrap_or(AgeGroup::Unknown)
        })
        .unwrap_or(AgeGroup::Unknown);

        let (slots, worn_count, worn_samples) = if d <= 18.0 {
            read_worn_slots(ent)
        } else {
            (ClothingSlots::default(), 0, Vec::new())
        };

        if d <= 18.0 && rt.overhead_entities.len() < 12 {
            rt.overhead_entities.push((ent, key, sex, age));
        }
        if d <= 16.0 && natives::PED::IS_PED_ON_FOOT(ent) {
            rt.approach_candidates.push((ent, key, sex));
        }
        if d <= 20.0 && natives::PED::IS_PED_ON_FOOT(ent) && !natives::PED::IS_PED_IN_ANY_VEHICLE(ent, true, false, false) {
            rt.flirt_candidates.push((ent, key, sex));
        }
        let prox = (1.0 - (d / 25.0)).clamp(0.0, 1.0);
        rt.nearby_cache.push(NpcObservation {
            key,
            meta,
            slots,
            proximity: prox,
        });

        if d < best_dist {
            best_dist = d;
            best = FocusNpcInfo {
                key: Some(key),
                entity: ent,
                sex,
                distance: d,
                worn_count,
                worn_samples,
            };
        }
    }
    rt.focus_npc = best;
}

fn format_actor_label(actor: ActorKey) -> String {
    match actor {
        ActorKey::Hero(HeroId::Lucia) => "hero:Lucia".to_string(),
        ActorKey::Hero(HeroId::Jason) => "hero:Jason".to_string(),
        ActorKey::Npc(id) => format!("npc:{id}"),
    }
}

fn process_events(rt: &mut Runtime, clock: &str, real_sec: f64) {
    let items: Vec<(ArousalEvent, f32)> = with_core_mut(|c| {
        c.engine
            .drain_events()
            .into_iter()
            .map(|ev| {
                let a = match ev {
                    ArousalEvent::StageChanged { actor, .. }
                    | ArousalEvent::PeakReached { actor }
                    | ArousalEvent::Released { actor, .. }
                    | ArousalEvent::AdrenalineStateChanged { actor, .. } => c.engine.get(actor),
                };
                (ev, a)
            })
            .collect()
    })
    .unwrap_or_default();

    let allow_emit = (real_sec - rt.last_event_emit_sec) >= 0.05;
    for (ev, arousal) in items {
        match ev {
            ArousalEvent::StageChanged { actor, old, new } => {
                push_log(rt, clock, format!("Стадия {:?}: {} -> {}", actor, old.label_ru(), new.label_ru()));
                if allow_emit {
                    let is_hero = matches!(actor, ActorKey::Hero(_));
                    let js = format!(
                        r#"{{"event":"stage_changed","actor":"{}","hero":{},"stage":"{:?}","stageId":{},"arousal":{:.2}}}"#,
                        format_actor_label(actor),
                        is_hero,
                        new,
                        new as i32,
                        arousal
                    );
                    emit_event("pulse:stage_changed", &js);
                    public_api::notify_c_subscribers(&js);
                    rt.last_event_emit_sec = real_sec;
                }
            }
            ArousalEvent::PeakReached { actor } => {
                push_log(rt, clock, format!("ПИК возбуждения: {:?}", actor));
                let is_hero = matches!(actor, ActorKey::Hero(_));
                let js = format!(
                    r#"{{"event":"peak_reached","actor":"{}","hero":{},"arousal":{:.2}}}"#,
                    format_actor_label(actor),
                    is_hero,
                    arousal
                );
                emit_event("pulse:peak_reached", &js);
                public_api::notify_c_subscribers(&js);
            }
            ArousalEvent::Released { actor, intensity, drop_amount, afterglow_min, session_count } => {
                push_log(
                    rt,
                    clock,
                    format!(
                        "Разрядка {:?} (int={:.1}, -{:.0}%, AG={:.0}м, #{})",
                        actor, intensity, drop_amount, afterglow_min, session_count
                    ),
                );
                let is_hero = matches!(actor, ActorKey::Hero(_));
                let js = format!(
                    r#"{{"event":"released","actor":"{}","hero":{},"intensity":{:.2},"drop_amount":{:.2},"afterglow_min":{:.1},"session":{},"arousal":{:.2}}}"#,
                    format_actor_label(actor),
                    is_hero,
                    intensity,
                    drop_amount,
                    afterglow_min,
                    session_count,
                    arousal
                );
                emit_event("pulse:released", &js);
                public_api::notify_c_subscribers(&js);
            }
            ArousalEvent::AdrenalineStateChanged { actor, paused } => {
                push_log(
                    rt,
                    clock,
                    format!("Адреналин {:?}: {}", actor, if paused { "ПАУЗА" } else { "СНЯТ" }),
                );
                let is_hero = matches!(actor, ActorKey::Hero(_));
                let js = format!(
                    r#"{{"event":"adrenaline_changed","actor":"{}","hero":{},"paused":{},"arousal":{:.2}}}"#,
                    format_actor_label(actor),
                    is_hero,
                    paused,
                    arousal
                );
                emit_event("pulse:adrenaline_changed", &js);
                public_api::notify_c_subscribers(&js);
            }
        }
    }
}

unsafe extern "C" fn on_ostim_event(_name: *const c_char, _json: *const c_char, _ctx: *mut c_void) {
    OSTIM_RELEASE_PENDING.store(true, Ordering::Relaxed);
}

fn plugin_main() {
    let ini_path = resolve_ini_path();
    let cfg = load_config(&ini_path);
    let vh_log_path = match ini_path.rfind(['\\', '/']) {
        Some(i) => format!("{}\\ViceHook.log", &ini_path[..i]),
        None => "mods\\ViceHook.log".to_string(),
    };
    let vh_log_offset = std::fs::metadata(&vh_log_path).map(|m| m.len()).unwrap_or(0);
    save_config(&ini_path, &cfg);

    let (init_min, _, init_clock) = read_game_clock(0.0);
    let state_path = persistence::resolve_state_path(&ini_path);
    public_api::init_core(ArousalEngine::new(cfg, init_min), HeroId::Lucia, init_min);
    let restored_hero = with_core_mut(|c| persistence::load_state(&state_path, &mut c.engine, init_min, 0.0)).flatten();
    let init_hero = restored_hero.unwrap_or(HeroId::Lucia);
    with_core_mut(|c| c.active_hero = init_hero);

    let mut rt = Runtime {
        active_hero: init_hero,
        menu_open: false,
        tab: MenuTab::Overview,
        cursor: 0,
        ui_hero_edit: init_hero,
        settings_cat: 0,
        debug_rel_idx: 1,
        debug_time_idx: 0,
        log_scroll: 0,
        waiting_rebind_target: 0,
        manual_zone: None,
        last_zone: ZoneKind::Street,
        last_ped_count: 0,
        focus_npc: FocusNpcInfo::default(),
        time_offset_min: 0.0,
        events_log: VecDeque::new(),
        ini_path,
        claim_id: 0,
        owner_id: 0,
        last_scan_sec: -10.0,
        nearby_cache: Vec::new(),
        start_instant: Instant::now(),
        last_frame_sec: 0.0,
        last_event_emit_sec: 0.0,
        last_mutual_check_sec: -20.0,
        spark_npc_key: None,
        spark_npc_entity: None,
        spark_npc_sex: Sex::Other,
        spark_until_sec: 0.0,
        spark_last_turn_sec: 0.0,
        spark_is_initiative: false,
        approaching_npc: None,
        last_initiative_scan_sec: -5.0,
        initiative_cooldowns: HashMap::new(),
        approach_candidates: Vec::new(),
        flirt_candidates: Vec::new(),
        npc_flirt: None,
        last_flirt_scan_sec: -5.0,
        flirt_cooldowns: HashMap::new(),
        overhead_entities: Vec::new(),
        w2s_total: 0,
        w2s_shown: 0,
        w2s_sample: (0.0, 0.0),
        w2s_mode: "-",
        approach_cooldowns: HashMap::new(),
        last_approach_msg: None,
        held_npc: None,
        heart_tex: -1,
        heart_last_pct: -1,
        heart_last_state: 0,
        heart_buf: Vec::new(),
        vh_log_offset,
        last_ostim_rel_sec: -30.0,
        ostim_scene_start_sec: None,
        ostim_partner_key: None,
        vh_log_path,
        is_drunk: false,
        drunk_level: 0.0,
        last_partner_call_min: -999.0,
        last_head_look_sec: 0.0,
        head_look_active: false,
        spawn_f_idx: 0,
        spawn_m_idx: 0,
        spawn_aroused_male: false,
        state_path: state_path.clone(),
        last_state_save_sec: 0.0,
        last_ostim_probe_sec: -10.0,
        ostim_api_connected: false,
        ostim_scene_active: false,
        ostim_scene_id: None,
        ostim_pending_cmd_id: 0,
        ostim_participants: Vec::new(),
        ostim_climax_times: HashMap::new(),
        ostim_any_climax_in_scene: false,
        ostim_hero_climaxes: 0,
        pending_auto_exit_at: None,
        pending_ostim_start: None,
        last_stamina_mult: 1.0,
        last_stamina_ped: Entity::default(),
        vanilla_prompt_handle: 0,
        vanilla_prompt_label: String::new(),
        vanilla_prompt_target: None,
    };

    let menu_vk = with_core(|c| c.engine.config.menu_vk).unwrap_or(0xDD);
    rt.claim_id = claim_menu_key(menu_vk, 0);
    let kn = key_name(menu_vk);

    // Подписка на fallback-события OStimGTA и входящие команды шины ViceHook
    let m = MODULE_PTR.load(Ordering::Relaxed);
    let ev_climax = cstr("ostim:climax");
    let ev_end = cstr("ostim:scene_end");
    let sub1 = unsafe { sys::eventSubscribe(m, ev_climax.as_ptr(), on_ostim_event as *mut c_void, std::ptr::null_mut()) };
    let sub2 = unsafe { sys::eventSubscribe(m, ev_end.as_ptr(), on_ostim_event as *mut c_void, std::ptr::null_mut()) };
    let bus_ids = public_api::subscribe_bus_commands(m);
    if let Some(mtx) = CLEANUP_STATE.get() {
        if let Ok(mut ch) = mtx.lock() {
            ch.ostim_sub_id = sub1;
            ch.ostim_sub_id2 = sub2;
            ch.bus_sub_ids = bus_ids;
            ch.state_path = state_path;
        }
    }

    // Инициализируем отслеживание телефона для корректного VH_STATE_PHONE в gameState()
    let _ = unsafe { sys::phoneScreenOpen() };

    let state_note = if restored_hero.is_some() { " | состояние загружено" } else { "" };
    push_log(&mut rt, &init_clock, format!("Pulse v1.1 (API v1) загружен! Меню: {kn}{state_note}"));
    notify(&format!("Pulse v1.1 загружен! Меню: {kn}"));

    loop {
        let real_sec = rt.start_instant.elapsed().as_secs_f64();
        let dt_real = (real_sec - rt.last_frame_sec).clamp(0.0, 0.5) as f32;
        rt.last_frame_sec = real_sec;

        let (now_game_min, hour, clock) = read_game_clock(rt.time_offset_min);
        with_core_mut(|c| {
            c.now_game_min = now_game_min;
            c.real_sec = real_sec;
            c.active_hero = rt.active_hero;
            c.last_zone = rt.last_zone;
        });

        // Входящие команды шины ViceHook (pulse:cmd_*)
        public_api::process_bus_commands();

        // Прямой мост к OStimGTA v5.8+ C ABI
        poll_ostim_api(&mut rt, now_game_min, real_sec, &clock);

        // Авто-выход из сцены при достижении предела выносливости героя
        if let Some(exit_at) = rt.pending_auto_exit_at {
            if !rt.ostim_scene_active {
                rt.pending_auto_exit_at = None;
            } else if real_sec >= exit_at {
                rt.pending_auto_exit_at = None;
                if let Some(ref sid) = rt.ostim_scene_id {
                    let cmd = ostim_bridge::stop_scene(sid, true);
                    push_log(
                        &mut rt,
                        &clock,
                        format!("OStimGTA: авто-выход на пределе выносливости (cmd#{cmd})"),
                    );
                }
            }
        }

        // Fallback: события шины старого OStimGTA (только если C-ABI мост не подключён)
        if OSTIM_RELEASE_PENDING.swap(false, Ordering::Relaxed) && !rt.ostim_api_connected {
            rt.ostim_scene_start_sec = None;
            dismiss_spark(&mut rt, real_sec, false);
            let released_ent = release_held_npc(&mut rt, "OStimGTA событие", &clock);
            if real_sec - rt.last_ostim_rel_sec >= 8.0 {
                release_ostim_actors(
                    &mut rt,
                    released_ent,
                    1.2,
                    now_game_min,
                    real_sec,
                    &clock,
                    "OStimGTA событие",
                );
                rt.last_ostim_rel_sec = real_sec;
                push_log(&mut rt, &clock, "OStimGTA: перехвачена кульминация -> авто-разрядка!".into());
            }
        }

        // Очередь нажатий клавиш
        let keys: Vec<u32> = if let Some(mtx) = KEY_QUEUE.get() {
            mtx.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default()
        } else {
            Vec::new()
        };
        for vk in keys {
            handle_key(&mut rt, vk, &clock, now_game_min, real_sec);
        }
        if let Some(ent) = rt.pending_ostim_start.take() {
            start_ostim_scene(&mut rt, ent, &clock);
        }

        if rt.menu_open {
            unsafe {
                sys::blockGameInput(VH_BLOCK_KEYBOARD | VH_BLOCK_PAD_NAV | VH_BLOCK_MOUSE);
                for bvk in [
                    VK_TAB, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_RETURN, VK_ESCAPE, VK_Q, VK_E, VK_A, VK_D,
                    VK_PRIOR, VK_NEXT,
                ] {
                    sys::blockGameKey(bvk as i32);
                }
            }
            natives::PAD::DISABLE_CONTROL_ACTION(0, INPUT_PHONE, true);
        }

        let player = natives::PLAYER::PLAYER_PED_ID();
        if player.valid() && !natives::ENTITY::IS_ENTITY_DEAD(player) {
            let detected_hero = if natives::PED::IS_PED_MALE(player) {
                HeroId::Jason
            } else {
                HeroId::Lucia
            };
            if detected_hero != rt.active_hero {
                with_core_mut(|c| {
                    c.engine.catch_up_hero(detected_hero, now_game_min, real_sec);
                    c.active_hero = detected_hero;
                    c.state_dirty = true;
                });
                rt.active_hero = detected_hero;
                rt.ui_hero_edit = detected_hero;
                push_log(&mut rt, &clock, format!("Герой -> {} (dt пересчитан)", hero_name(detected_hero, current_lang())));
            }

            let interior = natives::INTERIOR::GET_INTERIOR_FROM_ENTITY(player);
            let zone = rt.manual_zone.unwrap_or(if interior > 0 {
                ZoneKind::Private
            } else {
                ZoneKind::Street
            });
            rt.last_zone = zone;

            let ctx = WorldContext {
                zone,
                hour,
                game_minutes: now_game_min,
                real_seconds: real_sec,
            };

            // Проверка нативного опьянения
            let drunk = natives::PED::_IS_PED_DRUNK(player);
            let d_level = natives::PED::_GET_PED_DRUNKNESS(player);
            rt.is_drunk = drunk || d_level > 0.05;
            rt.drunk_level = d_level;

            if real_sec - rt.last_scan_sec >= 0.5 {
                let ppos = natives::ENTITY::GET_ENTITY_COORDS(player, true);
                scan_nearby(&mut rt, player, ppos, &ctx);
                if !rt.ostim_api_connected {
                    poll_ostim_log(&mut rt, now_game_min, real_sec, &clock);
                }
                rt.last_scan_sec = real_sec;
            }

            let in_combat = natives::PED::IS_PED_IN_COMBAT(player, Entity::default());
            let wanted = natives::PLAYER::GET_PLAYER_WANTED_LEVEL(player) > 0;
            if in_combat || wanted {
                with_core_mut(|c| c.engine.set_adrenaline(ActorKey::Hero(rt.active_hero), true));
            } else if !rt.menu_open {
                with_core_mut(|c| c.engine.set_adrenaline(ActorKey::Hero(rt.active_hero), false));
            }

            // Инстинктивный поворот головы (LookAt) на открытых прохожих (если нет активной искры и сцены OStim)
            let is_sprinting = natives::TASK::IS_PED_SPRINTING(player) || natives::TASK::IS_PED_RUNNING(player);
            if rt.spark_npc_entity.is_none() && rt.held_npc.is_none() && !ostim_in_scene(&rt) {
                if !is_sprinting && !in_combat && rt.focus_npc.entity.valid() && rt.focus_npc.distance < 5.5 {
                    if real_sec - rt.last_head_look_sec >= 4.0 {
                        let npos = natives::ENTITY::GET_ENTITY_COORDS(rt.focus_npc.entity, true);
                        if let Some((yaw_deg, abs_deg)) = head_yaw_deg(player, npos, 40.0) {
                            if abs_deg < 85.0 {
                                unsafe { sys::pedBoneRotationSet(player, BONE_SKEL_HEAD, yaw_deg, 0.0, 0.0) };
                                rt.head_look_active = true;
                                rt.last_head_look_sec = real_sec;
                            }
                        }
                    }
                }
                if rt.head_look_active && real_sec - rt.last_head_look_sec >= 2.0 {
                    unsafe { sys::pedBoneRotationClear(player, BONE_SKEL_HEAD) };
                    rt.head_look_active = false;
                }
            }

            // Добавка от опьянения (+30% к фонду)
            if rt.is_drunk {
                with_core_mut(|c| c.engine.mod_external(ActorKey::Hero(rt.active_hero), 0.08 * dt_real, real_sec));
            }

            tick_held_npc(&mut rt, player, real_sec, &clock);
            tick_vanilla_approach_prompt(&mut rt, player, &ctx, in_combat, wanted, real_sec, &clock);
            tick_approaching_npc(&mut rt, player, in_combat, wanted, real_sec, &clock);
            check_mutual_spark(&mut rt, player, &clock, real_sec);
            tick_spark_focus(&mut rt, player, in_combat, wanted, real_sec, &clock);
            tick_npc_flirt(&mut rt, player, in_combat, wanted, real_sec, dt_real, &clock);
            with_core_mut(|c| c.engine.tick_active_hero(rt.active_hero, &ctx, dt_real, &rt.nearby_cache));
            process_events(&mut rt, &clock, real_sec);

            // Последствие пика >=90%: снижение множителя восстановления стамины (и строгий возврат в 1.0 вне пика/в бою/в сцене).
            let target_stamina_mult = if !ostim_in_scene(&rt) && !in_combat && !wanted && !rt.menu_open {
                with_core(|c| {
                    c.engine.get_state(ActorKey::Hero(rt.active_hero)).map(|st| {
                        if !st.is_adrenaline_paused() && !st.in_afterglow() && st.arousal >= 90.0 {
                            let t = ((st.arousal - 90.0) / 10.0).clamp(0.0, 1.0);
                            0.75 - 0.25 * t
                        } else {
                            1.0
                        }
                    })
                })
                .flatten()
                .unwrap_or(1.0)
            } else {
                1.0
            };
            if rt.last_stamina_ped != player && rt.last_stamina_ped.valid() && (rt.last_stamina_mult - 1.0).abs() > 0.01 {
                if natives::ENTITY::DOES_ENTITY_EXIST(rt.last_stamina_ped) {
                    natives::PED::_SET_STAMINA_RECHARGE_MULTIPLIER(rt.last_stamina_ped, 1.0);
                }
            }
            if (target_stamina_mult - rt.last_stamina_mult).abs() > 0.02 || rt.last_stamina_ped != player {
                natives::PED::_SET_STAMINA_RECHARGE_MULTIPLIER(player, target_stamina_mult);
                rt.last_stamina_mult = target_stamina_mult;
                rt.last_stamina_ped = player;
                if let Some(mtx) = CLEANUP_STATE.get() {
                    if let Ok(mut ch) = mtx.lock() {
                        ch.last_stamina_ped = player;
                        ch.stamina_modified = (target_stamina_mult - 1.0).abs() > 0.01;
                    }
                }
            }

            // Периодическое автосохранение состояния героев на диск (раз в 20с при изменениях)
            if (real_sec - rt.last_state_save_sec) >= 20.0 {
                rt.last_state_save_sec = real_sec;
                with_core_mut(|c| {
                    if c.state_dirty {
                        persistence::save_state(&rt.state_path, &c.engine, c.active_hero, now_game_min);
                        c.state_dirty = false;
                    }
                });
            }
        }

        if !rt.menu_open && is_gameplay_hud_visible() {
            render_hud(&mut rt, real_sec);
        }
        if rt.menu_open {
            render_menu(&rt, &clock);
        }

        unsafe { sys::scriptWait(0) };
    }
}

unsafe extern "C" fn on_key(
    vk: u32,
    _repeats: u16,
    _scan: u8,
    _ext: BOOL,
    _alt: BOOL,
    was_down: BOOL,
    is_up: BOOL,
) {
    if is_up == 0 && was_down == 0 {
        if let Some(mtx) = KEY_QUEUE.get() {
            if let Ok(mut q) = mtx.lock() {
                if q.len() < 32 {
                    q.push_back(vk);
                }
            }
        }
    }
}

unsafe extern "C" fn on_unload() {
    ostim_bridge::disconnect();
    let mut state_path = String::new();
    if let Some(mtx) = CLEANUP_STATE.get() {
        if let Ok(mut ch) = mtx.lock() {
            state_path = ch.state_path.clone();
            if ch.owner_id > 0 {
                sys::inputOwnerPop(ch.owner_id);
                ch.owner_id = 0;
            }
            if ch.claim_id > 0 {
                sys::inputRelease(ch.claim_id);
                ch.claim_id = 0;
            }
            if ch.ostim_sub_id > 0 {
                sys::eventUnsubscribe(ch.ostim_sub_id);
                ch.ostim_sub_id = 0;
            }
            if ch.ostim_sub_id2 > 0 {
                sys::eventUnsubscribe(ch.ostim_sub_id2);
                ch.ostim_sub_id2 = 0;
            }
            for id in ch.bus_sub_ids.drain(..) {
                sys::eventUnsubscribe(id);
            }
            if ch.heart_tex >= 0 {
                sys::releaseTexture(ch.heart_tex);
                ch.heart_tex = -1;
            }
            if ch.stamina_modified && ch.last_stamina_ped.valid() && natives::ENTITY::DOES_ENTITY_EXIST(ch.last_stamina_ped) {
                natives::PED::_SET_STAMINA_RECHARGE_MULTIPLIER(ch.last_stamina_ped, 1.0);
                ch.stamina_modified = false;
            }
            if ch.active_approach_ped.valid() {
                release_ped_control(ch.active_approach_ped);
                ch.active_approach_ped = Entity::default();
            }
            for ped in &mut ch.active_flirt_peds {
                if ped.valid() {
                    release_ped_control(*ped);
                    *ped = Entity::default();
                }
            }
            if ch.vanilla_prompt_handle != 0 {
                sys::hudPromptDelete(ch.vanilla_prompt_handle);
                ch.vanilla_prompt_handle = 0;
            }
        }
    }
    if !state_path.is_empty() {
        with_core(|c| persistence::save_state(&state_path, &c.engine, c.active_hero, c.now_game_min));
    }
    public_api::shutdown_core();
}

unsafe extern "C" fn script_entry() {
    vicehook::run_script(plugin_main);
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(module: HMODULE, reason: u32, _: *mut c_void) -> i32 {
    match reason {
        1 => {
            MODULE_PTR.store(module, Ordering::Relaxed);
            let _ = KEY_QUEUE.set(Mutex::new(VecDeque::new()));
            let _ = CLEANUP_STATE.set(Mutex::new(CleanupHandles { claim_id: 0, owner_id: 0, ostim_sub_id: 0, ostim_sub_id2: 0, bus_sub_ids: Vec::new(), state_path: String::new(), heart_tex: -1, last_stamina_ped: Entity::default(), stamina_modified: false, active_approach_ped: Entity::default(), active_flirt_peds: [Entity::default(); 2], vanilla_prompt_handle: 0 }));
            sys::scriptRegister(module, Some(script_entry));
            sys::keyboardHandlerRegister(Some(on_key));
            sys::unloadHandlerRegister(module, Some(on_unload));
        }
        0 => {
            on_unload();
            sys::keyboardHandlerUnregister(Some(on_key));
            sys::scriptUnregister(module);
        }
        _ => {}
    }
    1
}











