use crate::public_api::{with_core, with_core_mut};
use crate::{
    current_lang, cycle_display, cycle_zone_opt, display_label, dist3, ensure_heart_texture, hero_name,
    key_name, ostim_bridge, ostim_in_scene, other_hero_name, push_log, read_cam_basis, save_config,
    sex_label, spawn_aroused_npc, spawn_flirt_pair_debug, spawn_test_npc_named, stage_color,
    try_world_to_screen, wrap_idx, zone_label_opt, NpcFlirtPhase, Runtime, CLEANUP_STATE, FEMALE_SPAWNS,
    MALE_SPAWNS,
};
use std::ffi::CString;
use pulse_core::{ActorKey, AgeGroup, DisplayMode, HeroId, IdleMode, Language, Sex};
use vicehook::{natives, sys, Vector3};

// Встроенные шрифты ViceHook:
// 0 Segoe UI SemiBold, 1 Impact, 2 Bahnschrift Bold Condensed,
// 3 Bahnschrift SemiBold SemiCondensed, 4 Bahnschrift Light, 5 Georgia
const FONT_HEAD: i32 = 2;
const FONT_UI: i32 = 3;
const FONT_LIGHT: i32 = 4;

// Дизайн-токены Glassmorphism
const COL_BG_TOP: u32 = 0x0C101BE8;
const COL_BG_BOT: u32 = 0x090C14F0;
const COL_CARD: u32 = 0x131A29D8;
const COL_CARD_ALT: u32 = 0x172032D0;
const COL_BORDER: u32 = 0xFFFFFF1C;
const COL_BORDER_SOFT: u32 = 0xFFFFFF12;
const COL_ACCENT: u32 = 0xFF3E7BFF;
const COL_ACCENT_2: u32 = 0x9E5BFFFC;
const COL_ACCENT_SOFT: u32 = 0xFF3E7B34;
const COL_SEL_FROM: u32 = 0xFF3E7B3E;
const COL_SEL_TO: u32 = 0x8F52FF2E;
const COL_TEXT: u32 = 0xF2F5FAFF;
const COL_TEXT_DIM: u32 = 0x9AA8BCFF;
const COL_TEXT_MUTED: u32 = 0x6F7E94FF;
const COL_OK: u32 = 0x56E394FF;
const COL_WARN: u32 = 0xFFB54DFF;
const COL_BAD: u32 = 0xFF5D6EFF;
const COL_INFO: u32 = 0x5CC8FFFF;
const COL_TRACK: u32 = 0xFFFFFF1E;

const RELEASE_PRESETS_RU: &[(f32, &str)] = &[(0.6, "Лёгкая (0.6)"), (1.0, "Обычная (1.0)"), (1.6, "Интенс. (1.6)")];
const RELEASE_PRESETS_EN: &[(f32, &str)] = &[(0.6, "Light (0.6)"), (1.0, "Normal (1.0)"), (1.6, "Intense (1.6)")];
const TIME_PRESETS_RU: &[(f64, &str)] = &[(60.0, "+1 час"), (360.0, "+6 часов"), (1440.0, "+24 часа")];
const TIME_PRESETS_EN: &[(f64, &str)] = &[(60.0, "+1 hour"), (360.0, "+6 hours"), (1440.0, "+24 hours")];
const SETTINGS_CAT_NAMES_RU: &[&str] = &["Физиология", "NPC и ИИ", "HUD и звук", "Управление"];
const SETTINGS_CAT_NAMES_EN: &[&str] = &["Physiology", "NPC & AI", "HUD & Sound", "Controls"];

#[inline]
fn tr(lang: Language, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Language::Ru => ru,
        Language::En => en,
    }
}

fn release_presets(lang: Language) -> &'static [(f32, &'static str)] {
    match lang {
        Language::Ru => RELEASE_PRESETS_RU,
        Language::En => RELEASE_PRESETS_EN,
    }
}

fn time_presets(lang: Language) -> &'static [(f64, &'static str)] {
    match lang {
        Language::Ru => TIME_PRESETS_RU,
        Language::En => TIME_PRESETS_EN,
    }
}

fn settings_cats(lang: Language) -> &'static [&'static str] {
    match lang {
        Language::Ru => SETTINGS_CAT_NAMES_RU,
        Language::En => SETTINGS_CAT_NAMES_EN,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuTab {
    Overview = 0,
    Heroes = 1,
    Settings = 2,
    Npc = 3,
    Debug = 4,
    Log = 5,
    Language = 6,
}

impl MenuTab {
    pub(crate) const ALL: [MenuTab; 7] = [
        MenuTab::Overview,
        MenuTab::Heroes,
        MenuTab::Settings,
        MenuTab::Npc,
        MenuTab::Debug,
        MenuTab::Log,
        MenuTab::Language,
    ];

    pub(crate) fn title(self, lang: Language) -> &'static str {
        match (self, lang) {
            (MenuTab::Overview, Language::Ru) => "Обзор",
            (MenuTab::Overview, Language::En) => "Overview",
            (MenuTab::Heroes, Language::Ru) => "Герои",
            (MenuTab::Heroes, Language::En) => "Heroes",
            (MenuTab::Settings, Language::Ru) => "Настройки",
            (MenuTab::Settings, Language::En) => "Settings",
            (MenuTab::Npc, _) => "NPC",
            (MenuTab::Debug, Language::Ru) => "Дебаг",
            (MenuTab::Debug, Language::En) => "Debug",
            (MenuTab::Log, Language::Ru) => "Лог",
            (MenuTab::Log, Language::En) => "Log",
            (MenuTab::Language, Language::Ru) => "Язык",
            (MenuTab::Language, Language::En) => "Language",
        }
    }

    pub(crate) fn next(self) -> Self {
        Self::ALL[((self as usize) + 1) % Self::ALL.len()]
    }

    pub(crate) fn prev(self) -> Self {
        Self::ALL[((self as usize) + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

pub(crate) fn tab_item_count(rt: &Runtime) -> usize {
    match rt.tab {
        MenuTab::Overview => 1,
        MenuTab::Heroes => 7,
        MenuTab::Settings => {
            let items = match rt.settings_cat {
                0 => 7,
                1 => 6,
                2 => 6,
                _ => 3,
            };
            1 + items
        }
        MenuTab::Npc => 9,
        MenuTab::Debug => 8,
        MenuTab::Log => 1,
        MenuTab::Language => 2,
    }
}

#[inline]
fn cstr_ui(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap_or_else(|_| CString::new("").unwrap())
}

#[inline]
fn rect(x: f32, y: f32, w: f32, h: f32, rgba: u32) {
    unsafe { sys::drawRect(x, y, w, h, rgba) };
}

#[inline]
fn grad(x: f32, y: f32, w: f32, h: f32, from: u32, to: u32, across: bool, radius: f32) {
    unsafe { sys::drawGradient(x, y, w, h, from, to, i32::from(across), radius, 0.0) };
}

#[inline]
fn border(x: f32, y: f32, w: f32, h: f32, radius: f32, thickness: f32, rgba: u32) {
    unsafe { sys::drawGradient(x, y, w, h, rgba, rgba, 0, radius, thickness) };
}

#[inline]
fn blur_bg(x: f32, y: f32, w: f32, h: f32, strength: f32, tint: u32) {
    unsafe { sys::drawBlur(x, y, w, h, strength, tint) };
}

#[inline]
fn text_f(text: &str, x: f32, y: f32, size: f32, rgba: u32, align: i32, font: i32) {
    unsafe { sys::drawTextFont(cstr_ui(text).as_ptr(), x, y, size, rgba, align, font) };
}

#[inline]
fn text_w(text: &str, size: f32, font: i32) -> f32 {
    unsafe { sys::getTextWidthFont(cstr_ui(text).as_ptr(), size, font) }
}

fn draw_panel(x: f32, y: f32, w: f32, h: f32, radius: f32, bg: u32, border_col: u32) {
    grad(x, y, w, h, bg, bg, false, radius);
    border(x, y, w, h, radius, 0.0012, border_col);
}

fn draw_progress(x: f32, y: f32, w: f32, h: f32, ratio: f32, fill_from: u32, fill_to: u32) {
    let r = (h * 0.5).min(0.006);
    grad(x, y, w, h, COL_TRACK, COL_TRACK, false, r);
    let t = ratio.clamp(0.0, 1.0);
    if t > 0.01 {
        let fw = (w * t).max(h);
        grad(x, y, fw.min(w), h, fill_from, fill_to, true, r);
    }
}

fn draw_badge(x: f32, y: f32, label: &str, bg: u32, fg: u32, size: f32) -> f32 {
    let pad_x = 0.006;
    let tw = text_w(label, size, FONT_HEAD);
    let bw = tw + pad_x * 2.0;
    let bh = size + 0.007;
    grad(x, y, bw, bh, bg, bg, false, 0.004);
    text_f(label, x + bw * 0.5, y + 0.003, size, fg, 1, FONT_HEAD);
    bw
}

fn draw_section_header(x: f32, y: f32, w: f32, title: &str) {
    text_f(title, x + 0.004, y, 0.0115, COL_TEXT_MUTED, 0, FONT_HEAD);
    let tw = text_w(title, 0.0115, FONT_HEAD);
    let lx = x + tw + 0.012;
    if lx < x + w - 0.006 {
        rect(lx, y + 0.008, (x + w - 0.004) - lx, 0.0011, COL_BORDER_SOFT);
    }
}

fn draw_bool_pill(x_right: f32, y: f32, on: bool, lang: Language) {
    let w = 0.044;
    let h = 0.019;
    let bx = x_right - w;
    if on {
        grad(bx, y, w, h, 0x268C58E8, 0x56E394E8, true, h * 0.5);
        text_f(tr(lang, "ВКЛ", "ON"), bx + w * 0.5, y + 0.003, 0.011, 0x0B1510FF, 1, FONT_HEAD);
    } else {
        grad(bx, y, w, h, 0xFFFFFF16, 0xFFFFFF10, false, h * 0.5);
        border(bx, y, w, h, h * 0.5, 0.001, 0xFFFFFF22);
        text_f(tr(lang, "ВЫКЛ", "OFF"), bx + w * 0.5, y + 0.003, 0.011, COL_TEXT_MUTED, 1, FONT_HEAD);
    }
}

enum RowRight<'a> {
    Text(&'a str, u32),
    Toggle(bool),
    Slider(&'a str, f32, u32),
    Action(&'a str),
}

fn draw_menu_row(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    selected: bool,
    label: &str,
    right: RowRight<'_>,
    lang: Language,
) {
    if selected {
        grad(x, y, w, h, COL_SEL_FROM, COL_SEL_TO, true, 0.005);
        border(x, y, w, h, 0.005, 0.0012, 0xFF3E7B88);
        rect(x, y + 0.004, 0.0028, h - 0.008, COL_ACCENT);
    } else {
        grad(x, y, w, h, 0xFFFFFF07, 0xFFFFFF03, false, 0.005);
    }
    let lcol = if selected { COL_TEXT } else { 0xDCE3EEFF };
    text_f(label, x + 0.010, y + (h - 0.015) * 0.5, 0.0145, lcol, 0, FONT_UI);

    match right {
        RowRight::Text(v, col) => {
            text_f(v, x + w - 0.010, y + (h - 0.014) * 0.5, 0.0138, col, 2, FONT_UI);
        }
        RowRight::Toggle(on) => {
            draw_bool_pill(x + w - 0.010, y + (h - 0.019) * 0.5, on, lang);
        }
        RowRight::Slider(v, ratio, col) => {
            let bar_w = 0.068;
            let bar_x = x + w - 0.010 - bar_w;
            let bar_y = y + (h - 0.006) * 0.5;
            draw_progress(bar_x, bar_y, bar_w, 0.006, ratio, col, COL_ACCENT_2);
            text_f(v, bar_x - 0.008, y + (h - 0.014) * 0.5, 0.0135, COL_TEXT, 2, FONT_HEAD);
        }
        RowRight::Action(v) => {
            let tw = text_w(v, 0.0115, FONT_HEAD);
            let bw = tw + 0.014;
            let bh = h - 0.009;
            let bx = x + w - 0.010 - bw;
            let by = y + (h - bh) * 0.5;
            let bg = if selected { COL_ACCENT } else { 0xFFFFFF18 };
            let fg = if selected { 0xFFFFFFFF } else { COL_TEXT_DIM };
            grad(bx, by, bw, bh, bg, bg, false, 0.004);
            text_f(v, bx + bw * 0.5, by + (bh - 0.012) * 0.5, 0.0115, fg, 1, FONT_HEAD);
        }
    }
}

fn draw_segmented_row(x: f32, y: f32, w: f32, h: f32, selected: bool, items: &[&str], active_idx: usize) {
    if selected {
        border(x - 0.002, y - 0.002, w + 0.004, h + 0.004, 0.006, 0.0014, 0xFF3E7B99);
    }
    let n = items.len().max(1) as f32;
    let gap = 0.004;
    let sw = (w - gap * (n - 1.0)) / n;
    for (i, label) in items.iter().enumerate() {
        let sx = x + (i as f32) * (sw + gap);
        let active = i == active_idx;
        if active {
            grad(sx, y, sw, h, COL_ACCENT, COL_ACCENT_2, true, 0.005);
            text_f(label, sx + sw * 0.5, y + (h - 0.0125) * 0.5, 0.012, 0xFFFFFFFF, 1, FONT_HEAD);
        } else {
            grad(sx, y, sw, h, 0xFFFFFF0D, 0xFFFFFF07, false, 0.005);
            text_f(label, sx + sw * 0.5, y + (h - 0.0125) * 0.5, 0.012, COL_TEXT_DIM, 1, FONT_UI);
        }
    }
}

fn log_line_color(line: &str) -> u32 {
    if line.contains("ОТКАЗ") || line.contains("ошибк") || line.contains("не удалось") || line.contains("shutdown") {
        COL_BAD
    } else if line.contains("ИСКРА") || line.contains("Инициатива") || line.contains("оргазм") || line.contains("ПИК") {
        0xFF85B8FF
    } else if line.contains("ДА!") || line.contains("принята") || line.contains("подключён") || line.contains("Сохранено") {
        COL_OK
    } else if line.contains("OStim") || line.contains("Разрядка") || line.contains("Сцена") {
        COL_INFO
    } else if line.contains("Адреналин") || line.contains("пределе") {
        COL_WARN
    } else {
        0xD5DFECFF
    }
}

fn row_hint(rt: &Runtime, lang: Language) -> &'static str {
    match rt.tab {
        MenuTab::Overview => tr(
            lang,
            "Переключает ручной оверрайд зоны окружения (Авто определяет интерьер/улицу).",
            "Switches manual environment zone override (Auto detects interior vs street).",
        ),
        MenuTab::Heroes => match rt.cursor {
            0 => tr(
                lang,
                "Выберите профиль героя для настройки (не переключает персонажа в игре).",
                "Select hero profile to configure (does not switch active character in-game).",
            ),
            1 => tr(
                lang,
                "Влияет на длительность Afterglow и скорость восстановления после разрядки.",
                "Affects Afterglow duration and post-climax recovery speed.",
            ),
            2 => tr(
                lang,
                "Устанавливает базовое и текущее либидо выбранного героя (влияет на скорость роста).",
                "Sets base & current libido for selected hero (scales arousal gain).",
            ),
            3 => tr(
                lang,
                "Сколько либидо восстанавливается за каждые игровые сутки без разрядки.",
                "How much libido recovers per in-game day without release.",
            ),
            4 => tr(
                lang,
                "Насколько временно проседает либидо после каждой разрядки.",
                "How much libido temporarily dips after each release.",
            ),
            5 => tr(
                lang,
                "Множитель реакции на открытую одежду мужчин рядом.",
                "Multiplier for arousal reaction to nearby male outfits.",
            ),
            _ => tr(
                lang,
                "Множитель реакции на открытую одежду женщин рядом.",
                "Multiplier for arousal reaction to nearby female outfits.",
            ),
        },
        MenuTab::Settings => {
            if rt.cursor == 0 {
                return tr(
                    lang,
                    "Стрелки ←/→ (или A/D) переключают раздел настроек.",
                    "Arrows ←/→ (or A/D) switch settings category.",
                );
            }
            let i = rt.cursor - 1;
            match rt.settings_cat {
                0 => match i {
                    0 => tr(
                        lang,
                        "Что происходит с возбуждением в спокойной обстановке без внешних триггеров.",
                        "Arousal behavior in calm situations with no external triggers.",
                    ),
                    1 => tr(
                        lang,
                        "Базовая скорость пассивного роста возбуждения за 1 игровой час.",
                        "Base passive arousal growth rate per 1 in-game hour.",
                    ),
                    2 => tr(
                        lang,
                        "Базовая длительность фазы отдыха (Afterglow) после обычной разрядки.",
                        "Base Afterglow recovery duration (in-game minutes) after release.",
                    ),
                    3 => tr(
                        lang,
                        "Сколько секунд после боя/розыска сохраняется пауза адреналина.",
                        "How many seconds adrenaline pause lasts after combat/wanted ends.",
                    ),
                    4 => tr(
                        lang,
                        "Нелинейное торможение роста после 65% и 85% — пик достигается заметно тяжелее.",
                        "Non-linear growth tapering above 65% and 85% — peak is harder to reach.",
                    ),
                    5 => tr(
                        lang,
                        "Без реальных стимулов (локация, одежда, алкоголь, сцена) пассивный рост стопится на 88%.",
                        "Without real stimuli (zone, outfits, alcohol, scene) passive growth caps at 88%.",
                    ),
                    _ => tr(
                        lang,
                        "Автоматически завершает сцену OStimGTA после разрядки, когда выносливость героя на пределе.",
                        "Automatically ends OStimGTA scene after climax once hero hits endurance limit.",
                    ),
                },
                1 => match i {
                    0 => tr(
                        lang,
                        "Шанс появления случайного сильно возбуждённого NPC в толпе.",
                        "Chance of spawning an unusually aroused NPC in the crowd.",
                    ),
                    1 => tr(
                        lang,
                        "При >=50% у обоих возникает взаимная искра ([Y] сцена / [N] отказ).",
                        "Triggers Mutual Spark when both >=50% ([Y] scene / [N] decline).",
                    ),
                    2 => tr(
                        lang,
                        "Вероятность срабатывания взаимной искры при сближении с подходящим NPC.",
                        "Probability of Mutual Spark when near a compatible NPC.",
                    ),
                    3 => tr(
                        lang,
                        "NPC с высоким возбуждением сами подходят к игроку и предлагают сцену.",
                        "Highly aroused NPCs walk up to the player and initiate contact.",
                    ),
                    4 => tr(
                        lang,
                        "Минимальный уровень возбуждения NPC для самостоятельного подхода.",
                        "Minimum NPC arousal required to initiate an approach.",
                    ),
                    _ => tr(
                        lang,
                        "Свободные NPC на улице сами флиртуют друг с другом и дают ауру игроку рядом.",
                        "Free street NPCs flirt with each other and grant nearby arousal aura.",
                    ),
                },
                2 => match i {
                    0 => tr(
                        lang,
                        "HUD героя: в динамическом режиме >=70% видно всегда, в «Выкл» скрыто полностью.",
                        "Hero HUD: Dynamic keeps >=70% always visible; Off hides completely.",
                    ),
                    1 => tr(
                        lang,
                        "HUD NPC: в динамическом режиме >=70% видно всегда, в «Выкл» скрыто полностью.",
                        "NPC HUD: Dynamic keeps >=70% always visible; Off hides completely.",
                    ),
                    2 => tr(
                        lang,
                        "Показывает чёткое значение процентов прямо внутри плавающего сердца HUD.",
                        "Displays crisp percentage directly inside the floating HUD heart.",
                    ),
                    3 => tr(
                        lang,
                        "Пульсирующая неоновая виньетка по краям экрана при возбуждении >=90%.",
                        "Pulsing neon screen edge vignette at >=90% arousal.",
                    ),
                    4 => tr(
                        lang,
                        "Подсказка звонка напарнику [K] при возбуждении >=75%.",
                        "Partner call prompt [K] when arousal >= 75%.",
                    ),
                    _ => tr(
                        lang,
                        "Минимальный интервал в игровых часах между звонками напарнику.",
                        "Minimum cooldown in in-game hours between partner calls.",
                    ),
                },
                _ => match i {
                    0 => tr(
                        lang,
                        "Нажмите Enter и любую клавишу на клавиатуре (Esc — отмена).",
                        "Press Enter then any key to bind menu toggle (Esc to cancel).",
                    ),
                    1 => tr(
                        lang,
                        "Нажмите Enter и выберите новую клавишу подката к NPC (Esc — отмена).",
                        "Press Enter then choose a new NPC approach key (Esc to cancel).",
                    ),
                    _ => tr(
                        lang,
                        "Принудительно записывает все текущие настройки в mods\\PulseArousal.ini.",
                        "Force-saves all current settings to mods\\PulseArousal.ini.",
                    ),
                },
            }
        }
        MenuTab::Npc => match rt.cursor {
            0 => tr(
                lang,
                "Закрепляет ближайшего NPC в постоянной памяти (не выгружается LRU-кешем).",
                "Pins nearest NPC in persistent memory (exempt from LRU eviction).",
            ),
            1 => tr(lang, "Сбрасывает возбуждение ближайшего NPC в 0%.", "Resets nearest NPC arousal to 0%."),
            2 => tr(
                lang,
                "Задаёт ближайшему NPC 100% возбуждения и сбрасывает его Afterglow.",
                "Sets nearest NPC arousal to 100% and clears their Afterglow.",
            ),
            3 => tr(
                lang,
                "Запускает тестовую разрядку ближайшего NPC с Afterglow.",
                "Triggers a test release with Afterglow on the nearest NPC.",
            ),
            4 => tr(
                lang,
                "←/→ выбор женской модели, Enter — заспавнить перед собой.",
                "←/→ select female model, Enter to spawn in front of you.",
            ),
            5 => tr(
                lang,
                "←/→ выбор мужской модели, Enter — заспавнить перед собой.",
                "←/→ select male model, Enter to spawn in front of you.",
            ),
            6 => tr(
                lang,
                "←/→ пол (Ж/М), Enter — спавн NPC сразу со 100% возбуждения (готов к подкату/флирту).",
                "←/→ sex (F/M), Enter to spawn NPC at 100% arousal (ready to approach/flirt).",
            ),
            7 => tr(
                lang,
                "Enter — спавн пары Ж+М (100%) лицом друг к другу с мгновенным запуском флирта.",
                "Enter — spawns an F+M pair (100%) facing each other and starts flirting immediately.",
            ),
            _ => tr(
                lang,
                "Полностью очищает временный кеш массовки (pinned NPC сохраняются).",
                "Clears temporary crowd LRU cache (pinned NPCs remain).",
            ),
        },
        MenuTab::Debug => match rt.cursor {
            0 => tr(
                lang,
                "Стрелки ←/→ меняют возбуждение активного героя шагом ±10%.",
                "Arrows ←/→ adjust active hero arousal by ±10%.",
            ),
            1 => tr(
                lang,
                "Стрелки ←/→ меняют возбуждение активного героя шагом ±25%.",
                "Arrows ←/→ adjust active hero arousal by ±25%.",
            ),
            2 => tr(
                lang,
                "Мгновенно сбрасывает возбуждение активного героя в 0%.",
                "Instantly resets active hero arousal to 0%.",
            ),
            3 => tr(
                lang,
                "Ставит 100% возбуждения и сбрасывает Afterglow для быстрого теста пика.",
                "Sets hero arousal to 100% and clears Afterglow for peak testing.",
            ),
            4 => tr(
                lang,
                "←/→ выбор интенсивности, Enter — запустить тестовую разрядку героя.",
                "←/→ choose intensity, Enter to trigger test hero release.",
            ),
            5 => tr(
                lang,
                "←/→ выбор интервала, Enter — перемотать время и пересчитать dt обоих героев.",
                "←/→ choose interval, Enter to fast-forward time for both heroes.",
            ),
            6 => tr(
                lang,
                "Показывает значки пола, проценты и статусы [ФЛИРТ]/[ИДЁТ] над головами NPC.",
                "Shows overhead sex icons, % and [FLIRT]/[COMING] debug tags above NPCs.",
            ),
            _ => tr(
                lang,
                "Тестовая пауза адреналина: замораживает рост возбуждения активного героя.",
                "Test adrenaline pause: freezes arousal growth for active hero.",
            ),
        },
        MenuTab::Log => tr(
            lang,
            "↑/↓ — прокрутка журнала событий (хранится до 60 записей). Enter — очистить.",
            "↑/↓ — scroll event log (up to 60 entries). Enter — clear.",
        ),
        MenuTab::Language => tr(
            lang,
            "Нажмите Enter или ←/→ для мгновенного переключения языка интерфейса (сохраняется в .ini).",
            "Press Enter or ←/→ to switch interface language immediately (auto-saved to .ini).",
        ),
    }
}

pub(crate) fn apply_menu_action(
    rt: &mut Runtime,
    tab: MenuTab,
    idx: usize,
    dir: f32,
    is_enter: bool,
    clock: &str,
    now_game_min: f64,
    real_sec: f64,
) {
    let player = natives::PLAYER::PLAYER_PED_ID();
    let hk = ActorKey::Hero(rt.active_hero);
    let mut logs: Vec<String> = Vec::new();
    let mut notify_msg: Option<String> = None;
    let lang = current_lang();

    with_core_mut(|core| match tab {
        MenuTab::Overview => {
            if idx == 0 && (is_enter || dir != 0.0) {
                rt.manual_zone = cycle_zone_opt(rt.manual_zone);
            }
        }
        MenuTab::Heroes => {
            if idx == 0 {
                if is_enter || dir != 0.0 {
                    rt.ui_hero_edit = match rt.ui_hero_edit {
                        HeroId::Lucia => HeroId::Jason,
                        HeroId::Jason => HeroId::Lucia,
                    };
                }
                return;
            }
            let h = rt.ui_hero_edit;
            match idx {
                1 => {
                    let p = core.engine.config.hero_mut(h);
                    p.endurance_mult = (p.endurance_mult + 0.1 * dir).clamp(0.3, 2.5);
                }
                2 => {
                    let p = core.engine.config.hero_mut(h);
                    p.initial_libido = (p.initial_libido + 5.0 * dir).clamp(0.0, 100.0);
                    core.engine.store.hero_mut(h).libido = p.initial_libido;
                    core.state_dirty = true;
                }
                3 => {
                    let p = core.engine.config.hero_mut(h);
                    p.libido_grow_per_day = (p.libido_grow_per_day + 0.5 * dir).clamp(0.0, 30.0);
                }
                4 => {
                    let p = core.engine.config.hero_mut(h);
                    p.libido_dip_per_release = (p.libido_dip_per_release + 0.5 * dir).clamp(0.0, 20.0);
                }
                5 => {
                    let p = core.engine.config.hero_mut(h);
                    p.nearby_male_weight = (p.nearby_male_weight + 0.1 * dir).clamp(0.0, 3.0);
                }
                6 => {
                    let p = core.engine.config.hero_mut(h);
                    p.nearby_female_weight = (p.nearby_female_weight + 0.1 * dir).clamp(0.0, 3.0);
                }
                _ => {}
            }
            save_config(&rt.ini_path, &core.engine.config);
        }
        MenuTab::Settings => {
            if idx == 0 {
                if is_enter || dir != 0.0 {
                    rt.settings_cat = wrap_idx(rt.settings_cat, 4, dir);
                }
                return;
            }
            let item = idx - 1;
            let cfg = &mut core.engine.config;
            let mut changed = false;
            match rt.settings_cat {
                0 => match item {
                    0 => {
                        cfg.idle_mode = match cfg.idle_mode {
                            IdleMode::SlowGrow => IdleMode::Freeze,
                            IdleMode::Freeze => IdleMode::SlowGrow,
                        };
                        changed = true;
                    }
                    1 => {
                        cfg.base_grow_per_game_hour = (cfg.base_grow_per_game_hour + 0.5 * dir).clamp(0.0, 60.0);
                        changed = true;
                    }
                    2 => {
                        cfg.base_afterglow_min = (cfg.base_afterglow_min + 5.0 * dir).clamp(5.0, 360.0);
                        changed = true;
                    }
                    3 => {
                        cfg.adrenaline_tail_sec = (cfg.adrenaline_tail_sec + 1.0 * dir).clamp(0.0, 60.0);
                        changed = true;
                    }
                    4 => {
                        cfg.high_arousal_taper_enabled = !cfg.high_arousal_taper_enabled;
                        changed = true;
                    }
                    5 => {
                        cfg.hard_peak_requires_stimulus = !cfg.hard_peak_requires_stimulus;
                        changed = true;
                    }
                    6 => {
                        cfg.auto_exit_scene_on_limit = !cfg.auto_exit_scene_on_limit;
                        changed = true;
                    }
                    _ => {}
                },
                1 => match item {
                    0 => {
                        cfg.npc_rare_peak_chance = (cfg.npc_rare_peak_chance + 0.01 * dir).clamp(0.0, 1.0);
                        changed = true;
                    }
                    1 => {
                        cfg.mutual_enabled = !cfg.mutual_enabled;
                        changed = true;
                    }
                    2 => {
                        cfg.mutual_chance = (cfg.mutual_chance + 0.05 * dir).clamp(0.0, 1.0);
                        changed = true;
                    }
                    3 => {
                        cfg.npc_initiative_enabled = !cfg.npc_initiative_enabled;
                        changed = true;
                    }
                    4 => {
                        cfg.npc_initiative_min_arousal =
                            (cfg.npc_initiative_min_arousal + 5.0 * dir).clamp(50.0, 100.0);
                        changed = true;
                    }
                    5 => {
                        cfg.npc_flirt_enabled = !cfg.npc_flirt_enabled;
                        changed = true;
                    }
                    _ => {}
                },
                2 => match item {
                    0 => {
                        cfg.hero_hud_mode = cycle_display(cfg.hero_hud_mode);
                        changed = true;
                    }
                    1 => {
                        cfg.npc_hud_mode = cycle_display(cfg.npc_hud_mode);
                        changed = true;
                    }
                    2 => {
                        cfg.hero_hud_show_percent = !cfg.hero_hud_show_percent;
                        changed = true;
                    }
                    3 => {
                        cfg.peak_fx_enabled = !cfg.peak_fx_enabled;
                        changed = true;
                    }
                    4 => {
                        cfg.partner_calls_enabled = !cfg.partner_calls_enabled;
                        changed = true;
                    }
                    5 => {
                        cfg.partner_call_cooldown_hours =
                            (cfg.partner_call_cooldown_hours + 1.0 * dir).clamp(1.0, 72.0);
                        changed = true;
                    }
                    _ => {}
                },
                _ => match item {
                    0 if is_enter => rt.waiting_rebind_target = 1,
                    1 if is_enter => rt.waiting_rebind_target = 2,
                    2 if is_enter => {
                        changed = true;
                        notify_msg = Some(
                            tr(
                                lang,
                                "Настройки сохранены в PulseArousal.ini",
                                "Settings saved to PulseArousal.ini",
                            )
                            .to_string(),
                        );
                        logs.push("Сохранено PulseArousal.ini".into());
                    }
                    _ => {}
                },
            }
            if changed {
                save_config(&rt.ini_path, cfg);
            }
        }
        MenuTab::Npc => match idx {
            0 if is_enter => {
                if let Some(ActorKey::Npc(id)) = rt.focus_npc.key {
                    if core.engine.store.pinned.contains_key(&id) {
                        core.engine.store.unpin(id);
                    } else {
                        core.engine.store.pin(id);
                    }
                }
            }
            1 if is_enter => {
                if let Some(key) = rt.focus_npc.key {
                    core.engine.set(key, 0.0, real_sec);
                }
            }
            2 if is_enter => {
                if let Some(key) = rt.focus_npc.key {
                    core.engine.set(key, 100.0, real_sec);
                    if let Some(st) = core.engine.store.get_mut(key) {
                        st.afterglow_remaining_min = 0.0;
                        st.afterglow_growth_mult = 1.0;
                    }
                    rt.last_mutual_check_sec = -20.0;
                    rt.last_scan_sec = -10.0;
                    logs.push("NPC возбуждение = 100% (afterglow сброшен)".into());
                }
            }
            3 if is_enter => {
                if let Some(key) = rt.focus_npc.key {
                    core.engine.trigger_release(key, 1.0, 1.0, now_game_min, real_sec);
                }
            }
            4 => {
                if is_enter {
                    if player.valid() {
                        let (m, lbl) = FEMALE_SPAWNS[rt.spawn_f_idx];
                        if spawn_test_npc_named(m, player, lbl).is_some() {
                            rt.last_scan_sec = -10.0;
                        }
                    }
                } else {
                    rt.spawn_f_idx = wrap_idx(rt.spawn_f_idx, FEMALE_SPAWNS.len(), dir);
                }
            }
            5 => {
                if is_enter {
                    if player.valid() {
                        let (m, lbl) = MALE_SPAWNS[rt.spawn_m_idx];
                        if spawn_test_npc_named(m, player, lbl).is_some() {
                            rt.last_scan_sec = -10.0;
                        }
                    }
                } else {
                    rt.spawn_m_idx = wrap_idx(rt.spawn_m_idx, MALE_SPAWNS.len(), dir);
                }
            }
            6 => {
                if !is_enter && dir != 0.0 {
                    rt.spawn_aroused_male = !rt.spawn_aroused_male;
                }
            }
            8 if is_enter => {
                core.engine.store.clear_crowd();
                logs.push("LRU-кеш массовки NPC очищен".into());
            }
            _ => {}
        },
        MenuTab::Debug => match idx {
            0 if is_enter || dir != 0.0 => {
                let v = core.engine.get(hk) + 10.0 * dir.signum();
                core.engine.set(hk, v, real_sec);
                core.state_dirty = true;
            }
            1 if is_enter || dir != 0.0 => {
                let v = core.engine.get(hk) + 25.0 * dir.signum();
                core.engine.set(hk, v, real_sec);
                core.state_dirty = true;
            }
            2 if is_enter => {
                core.engine.set(hk, 0.0, real_sec);
                core.state_dirty = true;
                logs.push("ГГ возбуждение = 0%".into());
            }
            3 if is_enter => {
                core.engine.set(hk, 100.0, real_sec);
                core.state_dirty = true;
                if let Some(st) = core.engine.store.get_mut(hk) {
                    st.afterglow_remaining_min = 0.0;
                    st.afterglow_growth_mult = 1.0;
                }
                rt.last_mutual_check_sec = -20.0;
                logs.push("ГГ возбуждение = 100% (afterglow сброшен)".into());
            }
            4 => {
                let presets = release_presets(lang);
                if is_enter {
                    let (intensity, label) = presets[rt.debug_rel_idx];
                    core.state_dirty = true;
                    core.engine.trigger_release(hk, intensity, 1.0, now_game_min, real_sec);
                    logs.push(format!("Тест разрядки: {label}"));
                } else {
                    rt.debug_rel_idx = wrap_idx(rt.debug_rel_idx, presets.len(), dir);
                }
            }
            5 => {
                let presets = time_presets(lang);
                if is_enter {
                    let (mins, label) = presets[rt.debug_time_idx];
                    rt.time_offset_min += mins;
                    core.engine.catch_up_hero(HeroId::Lucia, now_game_min + mins, real_sec);
                    core.engine.catch_up_hero(HeroId::Jason, now_game_min + mins, real_sec);
                    core.state_dirty = true;
                    logs.push(format!("Перемотка {label} (dt обоих героев)"));
                } else {
                    rt.debug_time_idx = wrap_idx(rt.debug_time_idx, presets.len(), dir);
                }
            }
            6 => {
                core.engine.config.npc_overhead_debug = !core.engine.config.npc_overhead_debug;
                save_config(&rt.ini_path, &core.engine.config);
            }
            7 if is_enter || dir != 0.0 => {
                let cur = core.engine.get_state(hk).map(|s| s.adrenaline_active).unwrap_or(false);
                core.engine.set_adrenaline(hk, !cur);
            }
            _ => {}
        },
        MenuTab::Log => {
            if is_enter {
                rt.events_log.clear();
                rt.log_scroll = 0;
            }
        }
        MenuTab::Language => {
            if is_enter || dir != 0.0 {
                let next_lang = if !is_enter {
                    match core.engine.config.language {
                        Language::Ru => Language::En,
                        Language::En => Language::Ru,
                    }
                } else if idx == 0 {
                    Language::Ru
                } else {
                    Language::En
                };
                if core.engine.config.language != next_lang {
                    core.engine.config.language = next_lang;
                    save_config(&rt.ini_path, &core.engine.config);
                    notify_msg = Some(
                        match next_lang {
                            Language::Ru => "Язык интерфейса: Русский",
                            Language::En => "Interface language: English",
                        }
                        .to_string(),
                    );
                    logs.push(format!("Language -> {:?}", next_lang));
                }
            }
        }
    });

    if tab == MenuTab::Npc && is_enter && player.valid() {
        if idx == 6 {
            let _ = spawn_aroused_npc(rt, player, rt.spawn_aroused_male, 100.0, now_game_min, real_sec, clock);
        } else if idx == 7 {
            let _ = spawn_flirt_pair_debug(rt, player, now_game_min, real_sec, clock);
        }
    }

    for m in logs {
        push_log(rt, clock, m);
    }
    if let Some(nmsg) = notify_msg {
        crate::notify(&nmsg);
    }
}

pub(crate) fn render_hud(rt: &mut Runtime, real_sec: f64) {
    let lang = current_lang();
    draw_overhead_markers(rt, real_sec, lang);
    let in_ostim = ostim_in_scene(rt);
    let hk = ActorKey::Hero(rt.active_hero);
    let (mode, partner_calls_enabled, approach_vk, peak_fx_enabled, show_pct, init_min_arousal, show_hero_hud) =
        with_core(|c| {
            (
                c.engine.config.hero_hud_mode,
                c.engine.config.partner_calls_enabled,
                c.engine.config.approach_vk,
                c.engine.config.peak_fx_enabled,
                c.engine.config.hero_hud_show_percent,
                c.engine.config.npc_initiative_min_arousal,
                c.engine.should_show_hud(hk, real_sec, rt.menu_open),
            )
        })
        .unwrap_or((DisplayMode::Off, false, 0x4A, true, true, 88.0, false));

    let hero_info = with_core(|c| {
        c.engine.get_state(hk).map(|st| {
            (
                st.arousal,
                st.is_adrenaline_paused(),
                st.in_afterglow(),
                st.last_change_real_sec,
                st.peak_impatience_sec,
            )
        })
    })
    .flatten();

    // Мягкая пульсирующая градиентная виньетка по краям экрана при пике >= 90%
    if peak_fx_enabled && !rt.menu_open && !in_ostim {
        if let Some((arousal, paused, ag, _, impatience)) = hero_info {
            if !paused && !ag && arousal >= 90.0 {
                let base_t = ((arousal - 90.0) / 10.0).clamp(0.0, 1.0);
                let imp_boost = (impatience / 120.0).clamp(0.0, 0.25);
                let intensity = (0.28 + 0.52 * base_t + imp_boost).clamp(0.0, 1.0);
                let pulse = 0.5 + 0.5 * ((real_sec * (2.6 + 1.4 * intensity as f64)).sin() as f32);
                let a = (20.0 + 48.0 * intensity * (0.65 + 0.35 * pulse)).round() as u32;
                let edge = 0xE61F6E00 | (a & 0xFF);
                let clear = 0xE61F6E00;
                let d_y = 0.060 + 0.025 * intensity;
                let d_x = 0.036 + 0.015 * intensity;
                grad(0.0, 0.0, 1.0, d_y, edge, clear, false, 0.0);
                grad(0.0, 1.0 - d_y, 1.0, d_y, clear, edge, false, 0.0);
                grad(0.0, 0.0, d_x, 1.0, edge, clear, true, 0.0);
                grad(1.0 - d_x, 0.0, d_x, 1.0, clear, edge, true, 0.0);
            }
        }
    }

    // Единая сетка правого нижнего угла
    let right_edge = 0.978_f32;
    let base_y = 0.916_f32;
    let pill_h = 0.042_f32;
    let heart_w = 0.032_f32;
    let heart_h = heart_w * (16.0 / 9.0);
    let hero_x = right_edge - heart_w;
    let hero_y = (base_y + pill_h) - heart_h - 0.008;

    // 1. Индикатор героя — чистое плавающее сердце без рамки и прямоугольного блока
    if show_hero_hud {
        if let Some((arousal, paused, ag, _, _)) = hero_info {
            let fill_t = (arousal / 100.0).clamp(0.0, 1.0);
            let opacity = match mode {
                DisplayMode::Always => 0.88 + 0.12 * fill_t,
                DisplayMode::Dynamic => 0.85 + 0.15 * fill_t,
                DisplayMode::Off => 0.0,
            };

            if opacity > 0.01 {
                let col = if paused {
                    COL_WARN
                } else if ag {
                    COL_INFO
                } else if arousal >= 90.0 {
                    0xFF1F66FF
                } else if arousal >= 65.0 {
                    COL_ACCENT
                } else if arousal >= 35.0 {
                    0xF45B84FF
                } else {
                    0xD57DA2FF
                };
                let a_byte = (opacity.clamp(0.0, 1.0) * 255.0) as u32;
                let state_key = (col & 0xFFFFFF00) | (paused as u32) | ((ag as u32) << 1);
                let tex = ensure_heart_texture(rt, arousal, col, state_key);
                if tex >= 0 {
                    unsafe { sys::drawImage(tex, hero_x, hero_y, heart_w, 0.0, opacity) };
                    if let Some(mtx) = CLEANUP_STATE.get() {
                        if let Ok(mut ch) = mtx.lock() {
                            ch.heart_tex = tex;
                        }
                    }
                }

                if show_pct {
                    let pct_txt = format!("{:.0}%", arousal);
                    let tx = hero_x + heart_w * 0.5;
                    let ty = hero_y + heart_h * 0.31;
                    let outline = 0x05070D00 | ((a_byte * 240) / 255);
                    let ox = 0.0010_f32;
                    let oy = 0.0017_f32;
                    for (dx, dy) in [(-ox, 0.0), (ox, 0.0), (0.0, -oy), (0.0, oy), (-ox, -oy), (ox, oy)] {
                        text_f(&pct_txt, tx + dx, ty + dy, 0.0155, outline, 1, FONT_HEAD);
                    }
                    text_f(&pct_txt, tx, ty, 0.0155, 0xFFFFFF00 | a_byte, 1, FONT_HEAD);
                }

                let tag = if paused {
                    tr(lang, "ПАУЗА", "PAUSED")
                } else if ag {
                    "AG"
                } else if rt.is_drunk {
                    tr(lang, "ПЬЯН", "DRUNK")
                } else if arousal >= 90.0 {
                    tr(lang, "ПИК", "PEAK")
                } else {
                    ""
                };
                if !tag.is_empty() {
                    let tx = hero_x + heart_w * 0.5;
                    let ty = hero_y + heart_h - 0.004;
                    text_f(tag, tx + 0.0008, ty + 0.0012, 0.0102, 0x05070D00 | a_byte, 1, FONT_HEAD);
                    text_f(tag, tx, ty, 0.0102, (col & 0xFFFFFF00) | a_byte, 1, FONT_HEAD);
                }

                if arousal >= 75.0 && partner_calls_enabled && !rt.menu_open && !in_ostim {
                    let call_hint = format!("[K] {}", other_hero_name(rt.active_hero, lang));
                    let cw = text_w(&call_hint, 0.011, FONT_HEAD) + 0.012;
                    let cy = hero_y - 0.024;
                    draw_panel(right_edge - cw, cy, cw, 0.019, 0.004, 0x0E121DD8, 0xFFB54D66);
                    text_f(&call_hint, right_edge - cw * 0.5, cy + 0.003, 0.011, COL_WARN, 1, FONT_HEAD);
                }
            }
        }
    }

    // 2. Карточка ближайшего NPC — значок пола + процент без полосы
    if !in_ostim {
        if let Some(nk) = rt.focus_npc.key {
            let npc_hud = with_core(|c| {
                if !c.engine.should_show_hud(nk, real_sec, rt.menu_open) {
                    return None;
                }
                let nst = c.engine.get_state(nk)?;
                Some((nst.meta.sex, nst.arousal, nst.stage(), nst.is_adrenaline_paused(), nst.in_afterglow()))
            })
            .flatten();
            if let Some((sex, arousal, stage, paused, ag)) = npc_hud {
                let col = stage_color(stage, paused, ag);
                let nw = 0.140;
                let nx = hero_x - nw - 0.010;
                draw_panel(nx, base_y, nw, pill_h, 0.008, 0x0D111CD8, (col & 0xFFFFFF00) | 0x66);
                draw_heart_meter(nx + 0.017, base_y + pill_h * 0.5, 0.009, 0.014, sex, arousal, col);

                let m_unit = tr(lang, "м", "m");
                let top_l = format!("NPC ({}) · {:.0}{m_unit}", sex_label(sex, lang), rt.focus_npc.distance);
                let pct_s = format!("{:.0}%", arousal);
                text_f(&top_l, nx + 0.032, base_y + 0.006, 0.0112, COL_TEXT_DIM, 0, FONT_UI);
                text_f(&pct_s, nx + nw - 0.009, base_y + 0.006, 0.016, COL_TEXT, 2, FONT_HEAD);
                text_f(stage.label(lang), nx + 0.032, base_y + 0.022, 0.0108, col, 0, FONT_LIGHT);
            }
        }
    }

    // Сколько ещё возбуждённых NPC рядом (>= порога инициативы)
    let count_other_hot = |exclude: Option<ActorKey>| -> usize {
        with_core(|c| {
            rt.approach_candidates
                .iter()
                .filter(|(_, k, _)| Some(*k) != exclude)
                .filter(|(_, k, _)| {
                    c.engine
                        .get_state(*k)
                        .is_some_and(|s| !s.is_adrenaline_paused() && !s.in_afterglow() && s.arousal >= init_min_arousal)
                })
                .count()
        })
        .unwrap_or(0)
    };

    // 3. Контекстный стек карточек над базовой линией
    let mut stack_y = (if show_hero_hud { hero_y } else { base_y }) - 0.008;
    if !rt.menu_open && !in_ostim {
        if show_hero_hud {
            if let Some((arousal, paused, ag, _, _)) = hero_info {
                if !paused && !ag && arousal >= 75.0 && partner_calls_enabled && mode != DisplayMode::Off {
                    stack_y -= 0.024;
                }
            }
        }

        let m_unit = tr(lang, "м", "m");
        let s_unit = tr(lang, "с", "s");

        if real_sec < rt.spark_until_sec && rt.spark_npc_key.is_some() {
            let left_s = (rt.spark_until_sec - real_sec).max(0.0);
            let sk = rt.spark_npc_key;
            let s_arousal = sk
                .and_then(|k| with_core(|c| c.engine.get_state(k).map(|s| s.arousal)).flatten())
                .unwrap_or(0.0);
            let s_dist = rt
                .spark_npc_entity
                .filter(|e| e.valid() && natives::ENTITY::DOES_ENTITY_EXIST(*e))
                .map(|e| {
                    let p = natives::PLAYER::PLAYER_PED_ID();
                    if p.valid() {
                        dist3(natives::ENTITY::GET_ENTITY_COORDS(p, true), natives::ENTITY::GET_ENTITY_COORDS(e, true))
                    } else {
                        0.0
                    }
                })
                .unwrap_or(0.0);
            let others = count_other_hot(sk);
            let who_col = match rt.spark_npc_sex {
                Sex::Female => 0xFF7FA8FF,
                Sex::Male => 0x67C1FFFF,
                Sex::Other => COL_TEXT_DIM,
            };
            let who_txt = if others > 0 {
                format!("{} · {:.0}% · {:.1}{m_unit}  (+{others})", sex_label(rt.spark_npc_sex, lang), s_arousal, s_dist)
            } else {
                format!("{} · {:.0}% · {:.1}{m_unit}", sex_label(rt.spark_npc_sex, lang), s_arousal, s_dist)
            };

            let cw = 0.228;
            let ch = 0.072;
            let cx = right_edge - cw;
            let cy = stack_y - ch;
            blur_bg(cx, cy, cw, ch, 0.45, 0x00000000);
            draw_panel(cx, cy, cw, ch, 0.008, 0x160C1CE8, 0xFF3E7BAA);
            grad(cx + 0.001, cy + 0.001, cw - 0.002, 0.003, COL_ACCENT, COL_ACCENT_2, true, 0.002);

            let title = if rt.spark_is_initiative {
                tr(lang, "ПОДКАТЫВАЕТ К ВАМ", "APPROACHING YOU")
            } else {
                tr(lang, "ВЗАИМНАЯ ИСКРА", "MUTUAL SPARK")
            };
            text_f(title, cx + 0.010, cy + 0.007, 0.0128, 0xFF94C2FF, 0, FONT_HEAD);
            text_f(&format!("{left_s:.0}{s_unit}"), cx + cw - 0.010, cy + 0.007, 0.0122, COL_TEXT_DIM, 2, FONT_HEAD);

            draw_overhead_marker_icon(cx + 0.017, cy + 0.032, 0.0052, 0.0088, rt.spark_npc_sex, who_col);
            text_f(&who_txt, cx + 0.028, cy + 0.025, 0.0120, COL_TEXT, 0, FONT_HEAD);

            let bw1 = draw_badge(cx + 0.010, cy + 0.044, tr(lang, "[Y] СЦЕНА", "[Y] SCENE"), 0x268C58E8, 0xF2FFF6FF, 0.0108);
            draw_badge(cx + 0.016 + bw1, cy + 0.044, tr(lang, "[N] ОТКАЗ", "[N] DECLINE"), 0xFFFFFF18, COL_TEXT_DIM, 0.0108);
        } else if let Some(ref app) = rt.approaching_npc {
            let a_arousal = with_core(|c| c.engine.get_state(app.key).map(|s| s.arousal))
                .flatten()
                .unwrap_or(0.0);
            let a_dist = if app.entity.valid() && natives::ENTITY::DOES_ENTITY_EXIST(app.entity) {
                let p = natives::PLAYER::PLAYER_PED_ID();
                if p.valid() {
                    dist3(natives::ENTITY::GET_ENTITY_COORDS(p, true), natives::ENTITY::GET_ENTITY_COORDS(app.entity, true))
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let others = count_other_hot(Some(app.key));
            let who_col = match app.sex {
                Sex::Female => 0xFF7FA8FF,
                Sex::Male => 0x67C1FFFF,
                Sex::Other => COL_TEXT_DIM,
            };
            let coming = tr(lang, "ИДЁТ", "COMING");
            let who_txt = if others > 0 {
                format!("{coming}: {} · {:.0}% · {:.1}{m_unit} (+{others})", sex_label(app.sex, lang), a_arousal, a_dist)
            } else {
                format!("{coming}: {} · {:.0}% · {:.1}{m_unit}", sex_label(app.sex, lang), a_arousal, a_dist)
            };
            let cw = (text_w(&who_txt, 0.012, FONT_HEAD) + 0.036).max(0.168);
            let ch = 0.028;
            let cx = right_edge - cw;
            let cy = stack_y - ch;
            blur_bg(cx, cy, cw, ch, 0.35, 0x00000000);
            draw_panel(cx, cy, cw, ch, 0.006, 0x160C1CE4, (who_col & 0xFFFFFF00) | 0x99);
            draw_overhead_marker_icon(cx + 0.015, cy + ch * 0.5, 0.0052, 0.0086, app.sex, who_col);
            text_f(&who_txt, cx + 0.026, cy + 0.006, 0.012, COL_TEXT, 0, FONT_HEAD);
        } else if let Some((ref msg, ok, until)) = rt.last_approach_msg {
            if real_sec < until {
                let cw = 0.214;
                let ch = 0.028;
                let cx = right_edge - cw;
                let cy = stack_y - ch;
                let col = if ok { COL_OK } else { COL_BAD };
                draw_panel(cx, cy, cw, ch, 0.006, 0x0D111CE0, (col & 0xFFFFFF00) | 0x88);
                rect(cx + 0.005, cy + 0.006, 0.0028, ch - 0.012, col);
                text_f(msg, cx + 0.013, cy + 0.006, 0.012, COL_TEXT, 0, FONT_UI);
            }
        } else if let Some(nk) = rt.focus_npc.key {
            if rt.focus_npc.distance <= 4.5 && rt.focus_npc.entity.valid() {
                let ak = key_name(approach_vk);
                let cd_left = rt.approach_cooldowns.get(&nk).map(|&u| (u - real_sec).max(0.0)).unwrap_or(0.0);
                let (hint, col) = if cd_left > 0.0 {
                    (
                        match lang {
                            Language::Ru => format!("[{ak}] Отказ ({cd_left:.0}с)"),
                            Language::En => format!("[{ak}] Cooldown ({cd_left:.0}s)"),
                        },
                        COL_TEXT_MUTED,
                    )
                } else {
                    (
                        match lang {
                            Language::Ru => format!("[{ak}] Подкатить ({})", sex_label(rt.focus_npc.sex, lang)),
                            Language::En => format!("[{ak}] Approach ({})", sex_label(rt.focus_npc.sex, lang)),
                        },
                        0xFF8FBFFF,
                    )
                };
                let cw = (text_w(&hint, 0.012, FONT_HEAD) + 0.024).max(0.138);
                let ch = 0.026;
                let cx = right_edge - cw;
                let cy = stack_y - ch;
                draw_panel(cx, cy, cw, ch, 0.006, 0x0D111CD4, (col & 0xFFFFFF00) | 0x66);
                rect(cx + 0.005, cy + 0.006, 0.0026, ch - 0.012, col);
                text_f(&hint, cx + 0.013, cy + 0.006, 0.012, COL_TEXT, 0, FONT_HEAD);
            }
        }
    }
}

fn draw_ellipse_poly(cx: f32, cy: f32, rx: f32, ry: f32, col: u32) {
    const N: usize = 10;
    let mut pts = [0.0_f32; N * 2];
    for i in 0..N {
        let a = (i as f32) * std::f32::consts::TAU / (N as f32);
        pts[i * 2] = cx + a.cos() * rx;
        pts[i * 2 + 1] = cy + a.sin() * ry;
    }
    unsafe { sys::drawPoly(pts.as_ptr(), N as i32, col) };
}

fn draw_heart_poly(sx: f32, cy: f32, rx: f32, ry: f32, col: u32) {
    let dx = rx * 0.48;
    let lobe_y = cy - ry * 0.24;
    let lr_x = rx * 0.56;
    let lr_y = ry * 0.52;
    draw_ellipse_poly(sx - dx, lobe_y, lr_x, lr_y, col);
    draw_ellipse_poly(sx + dx, lobe_y, lr_x, lr_y, col);
    let tri: [f32; 6] = [
        sx - rx * 1.00, cy - ry * 0.04,
        sx + rx * 1.00, cy - ry * 0.04,
        sx, cy + ry * 0.98,
    ];
    unsafe { sys::drawPoly(tri.as_ptr(), 3, col) };
}

fn draw_heart_meter(sx: f32, cy: f32, rx: f32, ry: f32, sex: Sex, arousal: f32, col: u32) {
    let t = (arousal / 100.0).clamp(0.0, 1.0);
    let outline = 0x090D16CC;
    let empty_fill = 0x1A2130E0;
    let full_y = ry * 1.15;
    let clip_top = cy + full_y - (full_y * 2.0) * t;
    let clip_h = (cy + full_y - clip_top).max(0.0);

    match sex {
        Sex::Female | Sex::Other => {
            draw_heart_poly(sx, cy, rx * 1.14, ry * 1.14, outline);
            draw_heart_poly(sx, cy, rx, ry, empty_fill);
            if t > 0.01 {
                unsafe { sys::clipBegin(sx - rx * 1.2, clip_top, rx * 2.4, clip_h) };
                draw_heart_poly(sx, cy, rx, ry, col);
                unsafe { sys::clipEnd() };
            }
            draw_ellipse_poly(sx - rx * 0.42, cy - ry * 0.34, rx * 0.17, ry * 0.13, 0xFFFFFF44);
        }
        Sex::Male => {
            let ox = rx * 1.04;
            let oy = ry * 1.16;
            let bg: [f32; 8] = [sx, cy - oy, sx + ox, cy, sx, cy + oy, sx - ox, cy];
            unsafe { sys::drawPoly(bg.as_ptr(), 4, outline) };
            let ix = rx * 0.86;
            let iy = ry * 0.98;
            let fg_empty: [f32; 8] = [sx, cy - iy, sx + ix, cy, sx, cy + iy, sx - ix, cy];
            unsafe { sys::drawPoly(fg_empty.as_ptr(), 4, empty_fill) };
            if t > 0.01 {
                unsafe { sys::clipBegin(sx - rx * 1.2, clip_top, rx * 2.4, clip_h) };
                unsafe { sys::drawPoly(fg_empty.as_ptr(), 4, col) };
                unsafe { sys::clipEnd() };
            }
            let glint: [f32; 6] = [sx, cy - iy * 0.76, sx + ix * 0.50, cy, sx, cy - iy * 0.05];
            unsafe { sys::drawPoly(glint.as_ptr(), 3, 0xFFFFFF38) };
        }
    }
}

fn draw_overhead_marker_icon(sx: f32, cy: f32, rx: f32, ry: f32, sex: Sex, col: u32) {
    let outline = 0x090D16CC;
    match sex {
        Sex::Female => {
            draw_heart_poly(sx, cy, rx * 1.20, ry * 1.20, outline);
            draw_heart_poly(sx, cy, rx, ry, col);
            draw_ellipse_poly(sx - rx * 0.44, cy - ry * 0.36, rx * 0.18, ry * 0.14, 0xFFFFFF55);
        }
        Sex::Male => {
            let ox = rx * 1.08;
            let oy = ry * 1.24;
            let bg: [f32; 8] = [sx, cy - oy, sx + ox, cy, sx, cy + oy, sx - ox, cy];
            unsafe { sys::drawPoly(bg.as_ptr(), 4, outline) };
            let ix = rx * 0.86;
            let iy = ry * 1.04;
            let fg: [f32; 8] = [sx, cy - iy, sx + ix, cy, sx, cy + iy, sx - ix, cy];
            unsafe { sys::drawPoly(fg.as_ptr(), 4, col) };
            let glint: [f32; 6] = [sx, cy - iy * 0.78, sx + ix * 0.54, cy, sx, cy - iy * 0.06];
            unsafe { sys::drawPoly(glint.as_ptr(), 3, 0xFFFFFF44) };
        }
        Sex::Other => {
            draw_ellipse_poly(sx, cy, rx * 0.86, ry * 0.86, outline);
            draw_ellipse_poly(sx, cy, rx * 0.68, ry * 0.68, col);
        }
    }
}

fn draw_overhead_markers(rt: &mut Runtime, real_sec: f64, lang: Language) {
    rt.w2s_total = rt.overhead_entities.len();
    rt.w2s_shown = 0;
    rt.w2s_sample = (0.0, 0.0);
    rt.w2s_mode = "-";
    let show_overhead = with_core(|c| c.engine.config.npc_overhead_debug).unwrap_or(false);
    if !show_overhead || ostim_in_scene(rt) {
        return;
    }
    let cam = read_cam_basis();
    let spark_active = !ostim_in_scene(rt) && real_sec < rt.spark_until_sec;
    let entities = rt.overhead_entities.clone();
    for (idx, (ent, key, sex, age)) in entities.into_iter().enumerate() {
        if !ent.valid() || natives::ENTITY::IS_ENTITY_DEAD(ent) {
            continue;
        }
        let pos = natives::ENTITY::GET_ENTITY_COORDS(ent, true);
        let head = Vector3::new(pos.x, pos.y, pos.z + 1.08);
        let (mut sx, mut sy) = (0.0_f32, 0.0_f32);
        let (visible, mode) = try_world_to_screen(&head, cam.as_ref(), &mut sx, &mut sy);
        if idx == 0 {
            rt.w2s_sample = (sx, sy);
            rt.w2s_mode = mode;
        }
        if !visible || sx < -0.05 || sx > 1.05 || sy < -0.05 || sy > 1.05 {
            continue;
        }
        let Some((arousal, stage, paused, ag)) = with_core(|c| {
            c.engine.get_state(key).map(|st| (st.arousal, st.stage(), st.is_adrenaline_paused(), st.in_afterglow()))
        })
        .flatten() else {
            continue;
        };
        rt.w2s_shown += 1;
        let is_spark = spark_active && rt.spark_npc_key == Some(key);
        let is_approaching = rt.approaching_npc.as_ref().is_some_and(|a| a.key == key);
        let is_flirting = rt.npc_flirt.as_ref().is_some_and(|f| f.key_a == key || f.key_b == key);
        let col = if is_spark || is_approaching {
            COL_ACCENT
        } else if is_flirting {
            0xFF66CCFF
        } else {
            stage_color(stage, paused, ag)
        };

        let rx = 0.0062_f32;
        let ry = 0.0112_f32;
        let cy = sy - 0.013;
        draw_overhead_marker_icon(sx, cy, rx, ry, sex, col);

        let sl = sex_label(sex, lang);
        let txt = if is_spark {
            if rt.spark_is_initiative {
                format!("{} {} {:.0}%", tr(lang, "ПОДКАТ", "APPROACH"), sl, arousal)
            } else {
                format!("{} {} {:.0}%", tr(lang, "ИСКРА", "SPARK"), sl, arousal)
            }
        } else if is_approaching {
            format!("{} {} {:.0}%", tr(lang, "ИДЁТ", "COMING"), sl, arousal)
        } else if is_flirting {
            format!("{} {:.0}%", tr(lang, "ФЛИРТ", "FLIRT"), arousal)
        } else if ag {
            format!("{:.0}% AG", arousal)
        } else if age == AgeGroup::Unknown {
            format!("{:.0}% {}", arousal, sl)
        } else {
            format!("{:.0}% {} {}", arousal, sl, age.label(lang))
        };
        let pw = (text_w(&txt, 0.011, FONT_HEAD) + 0.014).max(0.044);
        let px = sx - pw * 0.5;
        let py = cy - ry - 0.022;
        draw_panel(px, py, pw, 0.018, 0.005, 0x0B0F19DC, (col & 0xFFFFFF00) | 0x77);
        text_f(&txt, sx, py + 0.003, 0.011, COL_TEXT, 1, FONT_HEAD);
    }
}

pub(crate) fn render_menu(rt: &Runtime, clock: &str) {
    let lang = current_lang();
    let x = 0.028_f32;
    let y = 0.062_f32;
    let w = 0.474_f32;
    let h = 0.818_f32;
    let pad = 0.014_f32;
    let ix = x + pad;
    let iw = w - pad * 2.0;

    // Стеклянный корпус меню с неоновой верхней линией
    blur_bg(x, y, w, h, 0.60, 0x00000000);
    grad(x, y, w, h, COL_BG_TOP, COL_BG_BOT, false, 0.012);
    border(x, y, w, h, 0.012, 0.0014, COL_BORDER);
    grad(x + 0.010, y + 0.001, w - 0.020, 0.0032, COL_ACCENT, COL_ACCENT_2, true, 0.002);

    // 1. Шапка
    text_f("PULSE", ix, y + 0.013, 0.022, COL_TEXT, 0, FONT_HEAD);
    let bw_sub = draw_badge(ix + 0.056, y + 0.017, "AROUSAL", COL_ACCENT_SOFT, 0xFF9EC7FF, 0.0102);
    let bw_ver = draw_badge(ix + 0.062 + bw_sub, y + 0.017, "v1.1", 0xFFFFFF16, COL_TEXT_DIM, 0.0102);
    let (ostim_lbl, ostim_bg, ostim_fg) = if rt.ostim_api_connected {
        ("OStim C-ABI", 0x268C5899, COL_OK)
    } else {
        ("OStim log", 0xFFFFFF18, COL_TEXT_DIM)
    };
    draw_badge(ix + 0.068 + bw_sub + bw_ver, y + 0.017, ostim_lbl, ostim_bg, ostim_fg, 0.0102);
    text_f(
        &format!("{}  ·  {}", hero_name(rt.active_hero, lang), clock),
        x + w - pad,
        y + 0.018,
        0.0125,
        COL_TEXT_DIM,
        2,
        FONT_UI,
    );

    let hk = ActorKey::Hero(rt.active_hero);

    // 2. Постоянная карточка активного героя
    let card_y = y + 0.047;
    let card_h = 0.050;
    with_core(|core| {
        if let Some(st) = core.engine.get_state(hk) {
            let col = stage_color(st.stage(), st.is_adrenaline_paused(), st.in_afterglow());
            draw_panel(ix, card_y, iw, card_h, 0.008, COL_CARD, COL_BORDER_SOFT);
            let h_sex = if rt.active_hero == HeroId::Lucia { Sex::Female } else { Sex::Male };
            draw_heart_meter(ix + 0.022, card_y + card_h * 0.5, 0.011, 0.016, h_sex, st.arousal, col);

            text_f(
                &format!("{:.1}%", st.arousal),
                ix + 0.040,
                card_y + 0.012,
                0.022,
                COL_TEXT,
                0,
                FONT_HEAD,
            );
            let mut bx = ix + 0.098;
            bx += draw_badge(bx, card_y + 0.016, st.stage().label(lang), (col & 0xFFFFFF00) | 0x33, col, 0.0105) + 0.005;
            if st.is_adrenaline_paused() {
                bx += draw_badge(bx, card_y + 0.016, tr(lang, "АДРЕНАЛИН", "ADRENALINE"), 0xFFB54D33, COL_WARN, 0.010) + 0.005;
            }
            if st.in_afterglow() {
                let m_u = tr(lang, "м", "m");
                bx += draw_badge(
                    bx,
                    card_y + 0.016,
                    &format!("AG {:.0}{m_u}", st.afterglow_remaining_min),
                    0x5CC8FF33,
                    COL_INFO,
                    0.010,
                ) + 0.005;
            }
            if rt.is_drunk {
                let _ = draw_badge(bx, card_y + 0.016, tr(lang, "ПЬЯН", "DRUNK"), 0xFF9E4433, COL_WARN, 0.010);
            }

            let right_meta = match lang {
                Language::Ru => format!("Либидо {:.0}  ·  Серия {}  ·  {}", st.libido, st.session_count, rt.last_zone.label(lang)),
                Language::En => format!("Libido {:.0}  ·  Streak {}  ·  {}", st.libido, st.session_count, rt.last_zone.label(lang)),
            };
            text_f(&right_meta, ix + iw - 0.010, card_y + 0.018, 0.0115, COL_TEXT_DIM, 2, FONT_UI);
        }
    });

    // 3. Панель вкладок (7 разделов: включая отдельную вкладку Язык / Language)
    let tab_y = card_y + card_h + 0.010;
    let tab_h = 0.030;
    let tab_n = MenuTab::ALL.len() as f32;
    let tab_gap = 0.0035;
    let tab_w = (iw - tab_gap * (tab_n - 1.0)) / tab_n;
    for (i, t) in MenuTab::ALL.iter().enumerate() {
        let tx = ix + (i as f32) * (tab_w + tab_gap);
        let active = *t == rt.tab;
        if active {
            grad(tx, tab_y, tab_w, tab_h, COL_ACCENT, COL_ACCENT_2, true, 0.006);
            text_f(t.title(lang), tx + tab_w * 0.5, tab_y + 0.0085, 0.0114, 0xFFFFFFFF, 1, FONT_HEAD);
        } else {
            grad(tx, tab_y, tab_w, tab_h, 0xFFFFFF0D, 0xFFFFFF06, false, 0.006);
            text_f(t.title(lang), tx + tab_w * 0.5, tab_y + 0.0085, 0.0112, COL_TEXT_DIM, 1, FONT_UI);
        }
    }

    // 4. Рабочая область контента
    let cy = tab_y + tab_h + 0.013;

    with_core(|core| match rt.tab {
        MenuTab::Overview => {
            let gap = 0.008;
            let hw = (iw - gap) * 0.5;
            let hh = 0.072;
            let m_u = tr(lang, "м", "m");
            for (i, (hid, st, accent)) in [
                (HeroId::Lucia, &core.engine.store.lucia, 0xFF7FA8FF),
                (HeroId::Jason, &core.engine.store.jason, 0x67C1FFFF),
            ]
            .into_iter()
            .enumerate()
            {
                let hx = ix + (i as f32) * (hw + gap);
                let is_act = hid == rt.active_hero;
                draw_panel(
                    hx,
                    cy,
                    hw,
                    hh,
                    0.008,
                    COL_CARD,
                    if is_act { (accent & 0xFFFFFF00) | 0x99 } else { COL_BORDER_SOFT },
                );
                let h_sex = if hid == HeroId::Lucia { Sex::Female } else { Sex::Male };
                draw_heart_meter(hx + 0.019, cy + hh * 0.5, 0.010, 0.015, h_sex, st.arousal, accent);
                let title = if is_act {
                    format!("{} · {}", hero_name(hid, lang), tr(lang, "АКТИВЕН", "ACTIVE"))
                } else {
                    hero_name(hid, lang).to_string()
                };
                text_f(&title, hx + 0.035, cy + 0.014, 0.012, accent, 0, FONT_HEAD);
                text_f(&format!("{:.1}%", st.arousal), hx + hw - 0.010, cy + 0.011, 0.018, COL_TEXT, 2, FONT_HEAD);
                text_f(
                    &format!(
                        "{}  ·  {} {:.0}  ·  AG {:.0}{m_u}  ·  #{}",
                        st.stage().label(lang),
                        tr(lang, "Либидо", "Libido"),
                        st.libido,
                        st.afterglow_remaining_min,
                        st.session_count
                    ),
                    hx + 0.035,
                    cy + 0.040,
                    0.0108,
                    COL_TEXT_DIM,
                    0,
                    FONT_LIGHT,
                );
            }

            let sy1 = cy + hh + 0.014;
            draw_section_header(ix, sy1, iw, tr(lang, "ИСТОЧНИКИ РОСТА (ПОСЛЕДНИЙ ТИК)", "GROWTH SOURCES (LAST TICK)"));
            let st = core.engine.get_state(hk).unwrap();
            let bd_y = sy1 + 0.019;
            let bd_h = 0.056;
            draw_panel(ix, bd_y, iw, bd_h, 0.007, COL_CARD_ALT, COL_BORDER_SOFT);
            if st.last_breakdown.items.is_empty() {
                text_f(
                    tr(lang, "Сейчас изменений нет (покой или пауза)", "No changes right now (idle or paused)"),
                    ix + 0.012,
                    bd_y + 0.020,
                    0.012,
                    COL_TEXT_MUTED,
                    0,
                    FONT_LIGHT,
                );
            } else {
                let mut bx = ix + 0.010;
                let mut by = bd_y + 0.009;
                for it in st.last_breakdown.items.iter().take(6) {
                    let s = format!("{} {:+.2}", it.source.label(lang), it.delta);
                    let col = if it.delta >= 0.0 { COL_OK } else { COL_BAD };
                    let w_b = text_w(&s, 0.0105, FONT_HEAD) + 0.012;
                    if bx + w_b > ix + iw - 0.010 {
                        bx = ix + 0.010;
                        by += 0.021;
                    }
                    if by < bd_y + bd_h - 0.012 {
                        let _ = draw_badge(bx, by, &s, (col & 0xFFFFFF00) | 0x22, col, 0.0105);
                    }
                    bx += w_b + 0.005;
                }
            }

            let sy2 = bd_y + bd_h + 0.014;
            draw_section_header(ix, sy2, iw, tr(lang, "СОСТОЯНИЕ МИРА И СИСТЕМ", "WORLD & SYSTEMS STATUS"));
            let wy = sy2 + 0.019;
            let wh = 0.072;
            draw_panel(ix, wy, iw, wh, 0.007, COL_CARD_ALT, COL_BORDER_SOFT);
            let col_w = iw * 0.5;
            let approach_s = if core.real_sec < rt.spark_until_sec && rt.spark_npc_key.is_some() {
                let sa = rt
                    .spark_npc_key
                    .and_then(|k| core.engine.get_state(k).map(|s| s.arousal))
                    .unwrap_or(0.0);
                format!("{} {:.0}% [Y/N]", sex_label(rt.spark_npc_sex, lang), sa)
            } else if let Some(ref app) = rt.approaching_npc {
                let aa = core.engine.get_state(app.key).map(|s| s.arousal).unwrap_or(0.0);
                format!("{} {} {:.0}%", tr(lang, "идёт", "coming"), sex_label(app.sex, lang), aa)
            } else {
                tr(lang, "нет", "none").to_string()
            };
            let flirt_s = match rt.npc_flirt.as_ref().map(|f| f.phase) {
                Some(NpcFlirtPhase::Approaching) => tr(lang, "сближение", "approaching"),
                Some(NpcFlirtPhase::Flirting) => tr(lang, "флирт!", "flirting!"),
                None => tr(lang, "нет", "none"),
            };
            let ostim_s = if rt.ostim_scene_active {
                tr(lang, "в сцене", "in scene")
            } else if rt.ostim_api_connected {
                tr(lang, "готов (C-ABI)", "ready (C-ABI)")
            } else {
                tr(lang, "фолбэк (log)", "fallback (log)")
            };
            let s_u = tr(lang, "с", "s");
            let items = [
                (tr(lang, "Педов рядом", "Nearby peds"), format!("{}", rt.last_ped_count)),
                ("OStimGTA", ostim_s.to_string()),
                (tr(lang, "Нетерпение (>=90%)", "Impatience (>=90%)"), format!("{:.0}{s_u}", st.peak_impatience_sec)),
                (tr(lang, "Стамина", "Stamina"), format!("{:.2}x", rt.last_stamina_mult)),
                (tr(lang, "Контакт / Подкат", "Contact / Approach"), approach_s),
                (tr(lang, "Флирт NPC↔NPC", "NPC↔NPC Flirt"), flirt_s.to_string()),
            ];
            for (i, (k, v)) in items.iter().enumerate() {
                let cx = ix + 0.012 + ((i % 2) as f32) * (col_w - 0.008);
                let ry_i = wy + 0.010 + ((i / 2) as f32) * 0.019;
                text_f(k, cx, ry_i, 0.0112, COL_TEXT_MUTED, 0, FONT_LIGHT);
                text_f(v, cx + col_w - 0.026, ry_i, 0.0112, COL_TEXT, 2, FONT_HEAD);
            }

            let sy3 = wy + wh + 0.014;
            draw_section_header(ix, sy3, iw, tr(lang, "БЫСТРЫЙ ОВЕРРАЙД ЗОНЫ", "QUICK ZONE OVERRIDE"));
            let r_y = sy3 + 0.019;
            draw_menu_row(
                ix,
                r_y,
                iw,
                0.034,
                rt.cursor == 0,
                tr(lang, "Зона (ручной оверрайд)", "Zone (manual override)"),
                RowRight::Text(zone_label_opt(rt.manual_zone, lang), COL_INFO),
                lang,
            );
        }

        MenuTab::Heroes => {
            let h_edit = rt.ui_hero_edit;
            let active_idx = if h_edit == HeroId::Lucia { 0 } else { 1 };
            draw_section_header(ix, cy, iw, tr(lang, "ВЫБОР ПРОФИЛЯ ДЛЯ НАСТРОЙКИ", "SELECT PROFILE TO CONFIGURE"));
            let segs = [tr(lang, "ЛЮСИЯ", "LUCIA"), tr(lang, "ДЖЕЙСОН", "JASON")];
            draw_segmented_row(ix, cy + 0.019, iw, 0.030, rt.cursor == 0, &segs, active_idx);

            let st = match h_edit {
                HeroId::Lucia => &core.engine.store.lucia,
                HeroId::Jason => &core.engine.store.jason,
            };
            let accent = if h_edit == HeroId::Lucia { 0xFF7FA8FF } else { 0x67C1FFFF };
            let card_h2 = 0.060;
            let card_y2 = cy + 0.059;
            draw_panel(ix, card_y2, iw, card_h2, 0.008, COL_CARD, (accent & 0xFFFFFF00) | 0x66);
            let h_sex = if h_edit == HeroId::Lucia { Sex::Female } else { Sex::Male };
            draw_heart_meter(ix + 0.022, card_y2 + card_h2 * 0.5, 0.011, 0.017, h_sex, st.arousal, accent);
            text_f(
                &format!("{}  ({:.1}%)", hero_name(h_edit, lang), st.arousal),
                ix + 0.042,
                card_y2 + 0.010,
                0.016,
                accent,
                0,
                FONT_HEAD,
            );
            text_f(
                &format!(
                    "{}: {}   ·   {}: {:.1}",
                    tr(lang, "Стадия", "Stage"),
                    st.stage().label(lang),
                    tr(lang, "Либидо", "Libido"),
                    st.libido
                ),
                ix + 0.042,
                card_y2 + 0.034,
                0.0118,
                COL_TEXT_DIM,
                0,
                FONT_UI,
            );
            let m_u = tr(lang, "м", "m");
            let s_u = tr(lang, "с", "s");
            text_f(
                &format!(
                    "AG: {:.0}{m_u}  ·  {}: {}  ·  {}: {:.0}{s_u}",
                    st.afterglow_remaining_min,
                    tr(lang, "Серия", "Streak"),
                    st.session_count,
                    tr(lang, "Нетерп.", "Impat."),
                    st.peak_impatience_sec
                ),
                ix + iw - 0.012,
                card_y2 + 0.022,
                0.0112,
                COL_TEXT_MUTED,
                2,
                FONT_LIGHT,
            );

            let p = core.engine.config.hero(h_edit);
            let s1 = card_y2 + card_h2 + 0.018;
            draw_section_header(ix, s1, iw, tr(lang, "ФИЗИОЛОГИЯ И ВЫНОСЛИВОСТЬ", "PHYSIOLOGY & ENDURANCE"));
            let r_h = 0.036;
            let r_gap = 0.042;
            draw_menu_row(
                ix,
                s1 + 0.020,
                iw,
                r_h,
                rt.cursor == 1,
                tr(lang, "Выносливость", "Endurance"),
                RowRight::Slider(&format!("{:.2}x", p.endurance_mult), (p.endurance_mult - 0.3) / 2.2, accent),
                lang,
            );
            draw_menu_row(
                ix,
                s1 + 0.020 + r_gap,
                iw,
                r_h,
                rt.cursor == 2,
                tr(lang, "Либидо (база / текущее)", "Libido (base / current)"),
                RowRight::Slider(&format!("{:.0}", p.initial_libido), p.initial_libido / 100.0, accent),
                lang,
            );
            draw_menu_row(
                ix,
                s1 + 0.020 + r_gap * 2.0,
                iw,
                r_h,
                rt.cursor == 3,
                tr(lang, "Рост либидо / сутки воздерж.", "Libido gain / abstinent day"),
                RowRight::Slider(&format!("+{:.1}", p.libido_grow_per_day), p.libido_grow_per_day / 30.0, COL_OK),
                lang,
            );
            draw_menu_row(
                ix,
                s1 + 0.020 + r_gap * 3.0,
                iw,
                r_h,
                rt.cursor == 4,
                tr(lang, "Спад либидо за разрядку", "Libido dip per release"),
                RowRight::Slider(&format!("-{:.1}", p.libido_dip_per_release), p.libido_dip_per_release / 20.0, COL_WARN),
                lang,
            );

            let s2 = s1 + 0.020 + r_gap * 4.0 + 0.014;
            draw_section_header(ix, s2, iw, tr(lang, "ПРИТЯЖЕНИЕ (РЕАКЦИЯ НА ОДЕЖДУ РЯДОМ)", "ATTRACTION (NEARBY OUTFITS)"));
            draw_menu_row(
                ix,
                s2 + 0.020,
                iw,
                r_h,
                rt.cursor == 5,
                tr(lang, "Вес реакции на мужчин (М)", "Male attraction weight (M)"),
                RowRight::Slider(&format!("{:.2}x", p.nearby_male_weight), p.nearby_male_weight / 3.0, 0x67C1FFFF),
                lang,
            );
            draw_menu_row(
                ix,
                s2 + 0.020 + r_gap,
                iw,
                r_h,
                rt.cursor == 6,
                tr(lang, "Вес реакции на женщин (Ж)", "Female attraction weight (F)"),
                RowRight::Slider(&format!("{:.2}x", p.nearby_female_weight), p.nearby_female_weight / 3.0, 0xFF7FA8FF),
                lang,
            );
        }

        MenuTab::Settings => {
            let cats = settings_cats(lang);
            draw_section_header(ix, cy, iw, tr(lang, "РАЗДЕЛ НАСТРОЕК", "SETTINGS CATEGORY"));
            draw_segmented_row(ix, cy + 0.019, iw, 0.030, rt.cursor == 0, cats, rt.settings_cat);

            let cfg = &core.engine.config;
            let s1 = cy + 0.064;
            let r_h = 0.034;
            let r_gap = 0.039;
            draw_section_header(ix, s1, iw, cats[rt.settings_cat]);
            let base = s1 + 0.022;
            let m_u = tr(lang, "м", "m");
            let s_u = tr(lang, "с", "s");

            match rt.settings_cat {
                0 => {
                    let idle_s = match cfg.idle_mode {
                        IdleMode::SlowGrow => tr(lang, "Медленный рост", "Slow Grow"),
                        IdleMode::Freeze => tr(lang, "Заморозка", "Freeze"),
                    };
                    draw_menu_row(ix, base, iw, r_h, rt.cursor == 1, tr(lang, "В покое (без триггеров)", "Idle behavior (no triggers)"), RowRight::Text(idle_s, COL_INFO), lang);
                    draw_menu_row(
                        ix,
                        base + r_gap,
                        iw,
                        r_h,
                        rt.cursor == 2,
                        tr(lang, "Базовый рост / игровой час", "Base growth / game hour"),
                        RowRight::Slider(&format!("{:.1}", cfg.base_grow_per_game_hour), cfg.base_grow_per_game_hour / 60.0, COL_ACCENT),
                        lang,
                    );
                    draw_menu_row(
                        ix,
                        base + r_gap * 2.0,
                        iw,
                        r_h,
                        rt.cursor == 3,
                        tr(lang, "Базовый Afterglow (мин)", "Base Afterglow (min)"),
                        RowRight::Slider(&format!("{:.0}{m_u}", cfg.base_afterglow_min), (cfg.base_afterglow_min - 5.0) / 355.0, COL_INFO),
                        lang,
                    );
                    draw_menu_row(
                        ix,
                        base + r_gap * 3.0,
                        iw,
                        r_h,
                        rt.cursor == 4,
                        tr(lang, "Хвост адреналина (сек)", "Adrenaline tail (sec)"),
                        RowRight::Slider(&format!("{:.0}{s_u}", cfg.adrenaline_tail_sec), cfg.adrenaline_tail_sec / 60.0, COL_WARN),
                        lang,
                    );
                    draw_menu_row(ix, base + r_gap * 4.0, iw, r_h, rt.cursor == 5, tr(lang, "Тяжёлый разгон к 100%", "Hard taper above 65%"), RowRight::Toggle(cfg.high_arousal_taper_enabled), lang);
                    draw_menu_row(ix, base + r_gap * 5.0, iw, r_h, rt.cursor == 6, tr(lang, "Пик >88% только от стимулов", "Peak >88% needs stimuli"), RowRight::Toggle(cfg.hard_peak_requires_stimulus), lang);
                    draw_menu_row(ix, base + r_gap * 6.0, iw, r_h, rt.cursor == 7, tr(lang, "Авто-выход на пределе выносл.", "Auto-exit scene on limit"), RowRight::Toggle(cfg.auto_exit_scene_on_limit), lang);
                }
                1 => {
                    draw_menu_row(
                        ix,
                        base,
                        iw,
                        r_h,
                        rt.cursor == 1,
                        tr(lang, "Шанс пикового NPC", "Rare peak NPC chance"),
                        RowRight::Slider(&format!("{:.0}%", cfg.npc_rare_peak_chance * 100.0), cfg.npc_rare_peak_chance, COL_ACCENT),
                        lang,
                    );
                    draw_menu_row(ix, base + r_gap, iw, r_h, rt.cursor == 2, tr(lang, "Взаимная искра (оба >=50%)", "Mutual Spark (both >=50%)"), RowRight::Toggle(cfg.mutual_enabled), lang);
                    draw_menu_row(
                        ix,
                        base + r_gap * 2.0,
                        iw,
                        r_h,
                        rt.cursor == 3,
                        tr(lang, "Шанс взаимной искры", "Mutual Spark chance"),
                        RowRight::Slider(&format!("{:.0}%", cfg.mutual_chance * 100.0), cfg.mutual_chance, COL_ACCENT),
                        lang,
                    );
                    draw_menu_row(ix, base + r_gap * 3.0, iw, r_h, rt.cursor == 4, tr(lang, "Инициатива NPC (подходят сами)", "NPC Initiative (auto-approach)"), RowRight::Toggle(cfg.npc_initiative_enabled), lang);
                    draw_menu_row(
                        ix,
                        base + r_gap * 4.0,
                        iw,
                        r_h,
                        rt.cursor == 5,
                        tr(lang, "Порог инициативы NPC", "NPC Initiative threshold"),
                        RowRight::Slider(
                            &format!("{:.0}%", cfg.npc_initiative_min_arousal),
                            (cfg.npc_initiative_min_arousal - 50.0) / 50.0,
                            COL_WARN,
                        ),
                        lang,
                    );
                    draw_menu_row(ix, base + r_gap * 5.0, iw, r_h, rt.cursor == 6, tr(lang, "Флирт NPC между собой", "Autonomous NPC↔NPC flirt"), RowRight::Toggle(cfg.npc_flirt_enabled), lang);
                }
                2 => {
                    draw_menu_row(ix, base, iw, r_h, rt.cursor == 1, tr(lang, "HUD героя", "Hero HUD mode"), RowRight::Text(display_label(cfg.hero_hud_mode, lang), COL_INFO), lang);
                    draw_menu_row(ix, base + r_gap, iw, r_h, rt.cursor == 2, tr(lang, "HUD NPC рядом", "Nearby NPC HUD"), RowRight::Text(display_label(cfg.npc_hud_mode, lang), COL_INFO), lang);
                    draw_menu_row(ix, base + r_gap * 2.0, iw, r_h, rt.cursor == 3, tr(lang, "Процент внутри сердца HUD", "Show % inside HUD heart"), RowRight::Toggle(cfg.hero_hud_show_percent), lang);
                    draw_menu_row(ix, base + r_gap * 3.0, iw, r_h, rt.cursor == 4, tr(lang, "Виньетка пика (>=90%)", "Peak screen vignette (>=90%)"), RowRight::Toggle(cfg.peak_fx_enabled), lang);
                    draw_menu_row(ix, base + r_gap * 4.0, iw, r_h, rt.cursor == 5, tr(lang, "Подсказка звонка напарнику [K]", "Partner call hint [K]"), RowRight::Toggle(cfg.partner_calls_enabled), lang);
                    let h_u = tr(lang, "ч", "h");
                    draw_menu_row(
                        ix,
                        base + r_gap * 5.0,
                        iw,
                        r_h,
                        rt.cursor == 6,
                        tr(lang, "Интервал звонка напарнику", "Partner call cooldown"),
                        RowRight::Slider(&format!("{:.0} {h_u}", cfg.partner_call_cooldown_hours), (cfg.partner_call_cooldown_hours - 1.0) / 71.0, COL_WARN),
                        lang,
                    );
                }
                _ => {
                    let wait_txt = tr(lang, "НАЖМИТЕ КЛАВИШУ... (Esc)", "PRESS ANY KEY... (Esc)");
                    let menu_kv = if rt.waiting_rebind_target == 1 { wait_txt.to_string() } else { key_name(cfg.menu_vk) };
                    let app_kv = if rt.waiting_rebind_target == 2 { wait_txt.to_string() } else { key_name(cfg.approach_vk) };
                    draw_menu_row(ix, base, iw, r_h, rt.cursor == 1, tr(lang, "Клавиша открытия меню", "Menu toggle key"), RowRight::Action(&menu_kv), lang);
                    draw_menu_row(ix, base + r_gap, iw, r_h, rt.cursor == 2, tr(lang, "Клавиша подката к NPC", "NPC approach key"), RowRight::Action(&app_kv), lang);
                    draw_menu_row(ix, base + r_gap * 2.0, iw, r_h, rt.cursor == 3, tr(lang, "Сохранить PulseArousal.ini сейчас", "Save PulseArousal.ini now"), RowRight::Action(tr(lang, "СОХРАНИТЬ", "SAVE")), lang);
                }
            }

            draw_panel(ix, y + h - 0.145, iw, 0.048, 0.007, COL_CARD_ALT, COL_BORDER_SOFT);
            text_f(tr(lang, "Автосохранение", "Auto-Save"), ix + 0.012, y + h - 0.138, 0.0112, COL_OK, 0, FONT_HEAD);
            text_f(
                tr(lang, "Все изменения сразу записываются в mods\\PulseArousal.ini", "All changes are immediately saved to mods\\PulseArousal.ini"),
                ix + 0.012,
                y + h - 0.119,
                0.011,
                COL_TEXT_MUTED,
                0,
                FONT_LIGHT,
            );
        }

        MenuTab::Npc => {
            draw_section_header(ix, cy, iw, tr(lang, "БЛИЖАЙШИЙ NPC", "NEAREST NPC"));
            let nc_y = cy + 0.019;
            let nc_h = 0.062;
            let m_u = tr(lang, "м", "m");
            if let Some(key) = rt.focus_npc.key {
                if let Some(st) = core.engine.get_state(key) {
                    let col = stage_color(st.stage(), st.is_adrenaline_paused(), st.in_afterglow());
                    draw_panel(ix, nc_y, iw, nc_h, 0.008, COL_CARD, (col & 0xFFFFFF00) | 0x66);
                    draw_heart_meter(ix + 0.022, nc_y + nc_h * 0.5, 0.011, 0.017, st.meta.sex, st.arousal, col);
                    text_f(
                        &format!("{} · {:.1}{m_u} · {}", sex_label(st.meta.sex, lang), rt.focus_npc.distance, st.stage().label(lang)),
                        ix + 0.040,
                        nc_y + 0.010,
                        0.0135,
                        COL_TEXT,
                        0,
                        FONT_HEAD,
                    );
                    text_f(&format!("{:.1}%", st.arousal), ix + iw - 0.012, nc_y + 0.008, 0.019, col, 2, FONT_HEAD);
                    let mut meta_s = match lang {
                        Language::Ru => format!(
                            "старт: {}  ·  AG: {:.0}м  ·  pin: {}  ·  одежда: {} шт.",
                            st.start_reason,
                            st.afterglow_remaining_min,
                            if st.pinned { "ДА" } else { "нет" },
                            rt.focus_npc.worn_count
                        ),
                        Language::En => format!(
                            "init: {}  ·  AG: {:.0}m  ·  pin: {}  ·  worn: {}",
                            st.start_reason,
                            st.afterglow_remaining_min,
                            if st.pinned { "YES" } else { "no" },
                            rt.focus_npc.worn_count
                        ),
                    };
                    if !rt.focus_npc.worn_samples.is_empty() {
                        meta_s.push_str("  ");
                        for (c, it) in rt.focus_npc.worn_samples.iter().take(2) {
                            meta_s.push_str(&format!("[{:X}:{:X}] ", c, it));
                        }
                    }
                    text_f(&meta_s, ix + 0.040, nc_y + 0.036, 0.0106, COL_TEXT_DIM, 0, FONT_LIGHT);
                }
            } else {
                draw_panel(ix, nc_y, iw, nc_h, 0.008, COL_CARD_ALT, COL_BORDER_SOFT);
                text_f(
                    tr(lang, "Рядом нет подходящих взрослых NPC", "No eligible adult NPCs nearby"),
                    ix + iw * 0.5,
                    nc_y + 0.024,
                    0.0128,
                    COL_TEXT_MUTED,
                    1,
                    FONT_LIGHT,
                );
            }

            let is_pinned = matches!(rt.focus_npc.key, Some(ActorKey::Npc(id)) if core.engine.store.pinned.contains_key(&id));
            let s1 = nc_y + nc_h + 0.014;
            draw_section_header(ix, s1, iw, tr(lang, "УПРАВЛЕНИЕ БЛИЖАЙШИМ NPC", "NEAREST NPC CONTROLS"));
            let r_h = 0.030;
            let r_gap = 0.035;
            draw_menu_row(ix, s1 + 0.018, iw, r_h, rt.cursor == 0, tr(lang, "Закрепить в памяти (Pin)", "Pin in memory"), RowRight::Toggle(is_pinned), lang);
            draw_menu_row(ix, s1 + 0.018 + r_gap, iw, r_h, rt.cursor == 1, tr(lang, "Сбросить возбуждение", "Reset arousal"), RowRight::Action("= 0%"), lang);
            draw_menu_row(ix, s1 + 0.018 + r_gap * 2.0, iw, r_h, rt.cursor == 2, tr(lang, "Задать максимум (сброс AG)", "Set max (clear AG)"), RowRight::Action("= 100%"), lang);
            draw_menu_row(ix, s1 + 0.018 + r_gap * 3.0, iw, r_h, rt.cursor == 3, tr(lang, "Тест разрядки NPC", "Test NPC release"), RowRight::Action(tr(lang, "ПУСК", "RUN")), lang);

            let s2 = s1 + 0.018 + r_gap * 4.0 + 0.012;
            draw_section_header(ix, s2, iw, tr(lang, "СПАВН И КЕШ МАССОВКИ", "SPAWN & CROWD CACHE"));
            draw_menu_row(ix, s2 + 0.018, iw, r_h, rt.cursor == 4, tr(lang, "Спавн (Ж) · ←/→ модель", "Spawn (F) · ←/→ model"), RowRight::Action(FEMALE_SPAWNS[rt.spawn_f_idx].1), lang);
            draw_menu_row(ix, s2 + 0.018 + r_gap, iw, r_h, rt.cursor == 5, tr(lang, "Спавн (М) · ←/→ модель", "Spawn (M) · ←/→ model"), RowRight::Action(MALE_SPAWNS[rt.spawn_m_idx].1), lang);
            let aroused_lbl = if rt.spawn_aroused_male {
                tr(lang, "М · 100%", "M · 100%")
            } else {
                tr(lang, "Ж · 100%", "F · 100%")
            };
            draw_menu_row(ix, s2 + 0.018 + r_gap * 2.0, iw, r_h, rt.cursor == 6, tr(lang, "Спавн возбуждённого · ←/→ пол", "Spawn aroused · ←/→ sex"), RowRight::Action(aroused_lbl), lang);
            draw_menu_row(ix, s2 + 0.018 + r_gap * 3.0, iw, r_h, rt.cursor == 7, tr(lang, "Спавн пары флирта (Ж+М)", "Spawn flirting pair (F+M)"), RowRight::Action(tr(lang, "ПАРА 100%", "PAIR 100%")), lang);
            draw_menu_row(ix, s2 + 0.018 + r_gap * 4.0, iw, r_h, rt.cursor == 8, tr(lang, "Очистить LRU-кеш массовки", "Clear crowd LRU cache"), RowRight::Action(tr(lang, "ОЧИСТИТЬ", "CLEAR")), lang);

            let ty_st = y + h - 0.118;
            draw_panel(ix, ty_st, iw, 0.036, 0.006, COL_CARD_ALT, COL_BORDER_SOFT);
            let caps = ostim_bridge::capabilities();
            let bg_s = if ostim_bridge::can_start_background_scene() { tr(lang, "ДА", "YES") } else { tr(lang, "НЕТ", "NO") };
            let hold_s = if rt.held_npc.is_some() { tr(lang, "ДА", "YES") } else { tr(lang, "нет", "no") };
            let stat_line = format!(
                "pin:{} · crowd:{} · hold:{} · OStim BG:{} (0x{:X}) · W2S({}):{}/{}",
                core.engine.store.pinned_len(),
                core.engine.store.crowd_len(),
                hold_s,
                bg_s,
                caps,
                rt.w2s_mode,
                rt.w2s_shown,
                rt.w2s_total,
            );
            text_f(&stat_line, ix + iw * 0.5, ty_st + 0.011, 0.0112, COL_TEXT_MUTED, 1, FONT_LIGHT);
        }

        MenuTab::Debug => {
            let st = core.engine.get_state(hk).unwrap();
            let s0 = cy;
            draw_section_header(ix, s0, iw, tr(lang, "ТЕКУЩИЕ ПОКАЗАТЕЛИ ПИКА", "PEAK TELEMETRY"));
            draw_panel(ix, s0 + 0.019, iw, 0.042, 0.007, COL_CARD_ALT, COL_BORDER_SOFT);
            let peak_col = if st.arousal >= 90.0 { COL_ACCENT } else { COL_TEXT_DIM };
            let s_u = tr(lang, "с", "s");
            let m_u = tr(lang, "м", "m");
            text_f(
                &format!(
                    "{}: {:.0}{s_u}   ·   {}: {:.2}x   ·   AG: {:.0}/{:.0}{m_u}",
                    tr(lang, "Нетерпение (>=90%)", "Impatience (>=90%)"),
                    st.peak_impatience_sec,
                    tr(lang, "Стамина", "Stamina"),
                    rt.last_stamina_mult,
                    st.afterglow_remaining_min,
                    st.afterglow_total_min
                ),
                ix + iw * 0.5,
                s0 + 0.032,
                0.0116,
                peak_col,
                1,
                FONT_HEAD,
            );

            let s1 = s0 + 0.072;
            draw_section_header(ix, s1, iw, tr(lang, "БЫСТРОЕ ИЗМЕНЕНИЕ ВОЗБУЖДЕНИЯ", "QUICK AROUSAL ADJUST"));
            let r_h = 0.032;
            let r_gap = 0.037;
            draw_menu_row(ix, s1 + 0.020, iw, r_h, rt.cursor == 0, tr(lang, "Изменить возбуждение (←/→)", "Adjust arousal (←/→)"), RowRight::Text("±10%", COL_INFO), lang);
            draw_menu_row(ix, s1 + 0.020 + r_gap, iw, r_h, rt.cursor == 1, tr(lang, "Изменить возбуждение (←/→)", "Adjust arousal (←/→)"), RowRight::Text("±25%", COL_INFO), lang);
            draw_menu_row(ix, s1 + 0.020 + r_gap * 2.0, iw, r_h, rt.cursor == 2, tr(lang, "Сбросить возбуждение", "Reset arousal"), RowRight::Action("= 0%"), lang);
            draw_menu_row(ix, s1 + 0.020 + r_gap * 3.0, iw, r_h, rt.cursor == 3, tr(lang, "Задать максимум (сброс AG)", "Set max (clear AG)"), RowRight::Action("= 100%"), lang);

            let s2 = s1 + 0.020 + r_gap * 4.0 + 0.012;
            draw_section_header(ix, s2, iw, tr(lang, "СИМУЛЯЦИЯ И ОТЛАДКА", "SIMULATION & DEBUG TOOLS"));
            draw_menu_row(
                ix,
                s2 + 0.020,
                iw,
                r_h,
                rt.cursor == 4,
                tr(lang, "Тест разрядки (←/→ пресет)", "Test release (←/→ preset)"),
                RowRight::Action(release_presets(lang)[rt.debug_rel_idx].1),
                lang,
            );
            draw_menu_row(
                ix,
                s2 + 0.020 + r_gap,
                iw,
                r_h,
                rt.cursor == 5,
                tr(lang, "Перемотать время (←/→ шаг)", "Fast-forward time (←/→ step)"),
                RowRight::Action(time_presets(lang)[rt.debug_time_idx].1),
                lang,
            );
            draw_menu_row(
                ix,
                s2 + 0.020 + r_gap * 2.0,
                iw,
                r_h,
                rt.cursor == 6,
                tr(lang, "Метки NPC над головой (дебаг)", "NPC overhead markers (debug)"),
                RowRight::Toggle(core.engine.config.npc_overhead_debug),
                lang,
            );
            draw_menu_row(
                ix,
                s2 + 0.020 + r_gap * 3.0,
                iw,
                r_h,
                rt.cursor == 7,
                tr(lang, "Пауза адреналина (тест)", "Adrenaline pause (test)"),
                RowRight::Toggle(st.adrenaline_active),
                lang,
            );
        }

        MenuTab::Log => {
            let total = rt.events_log.len();
            let visible = 19usize;
            let max_scroll = total.saturating_sub(visible);
            let scroll = rt.log_scroll.min(max_scroll);
            let header = if total == 0 {
                tr(lang, "ЖУРНАЛ СОБЫТИЙ (ПУСТ)", "EVENT LOG (EMPTY)").to_string()
            } else {
                let end = (scroll + visible).min(total);
                match lang {
                    Language::Ru => format!("ЖУРНАЛ СОБЫТИЙ ({}–{} ИЗ {})", scroll + 1, end, total),
                    Language::En => format!("EVENT LOG ({}–{} OF {})", scroll + 1, end, total),
                }
            };
            draw_section_header(ix, cy, iw, &header);

            let ly = cy + 0.020;
            let lh = (y + h - 0.104) - ly;
            draw_panel(ix, ly, iw, lh, 0.008, COL_CARD_ALT, COL_BORDER_SOFT);
            if total == 0 {
                text_f(
                    tr(lang, "Пока событий нет", "No events yet"),
                    ix + iw * 0.5,
                    ly + lh * 0.45,
                    0.013,
                    COL_TEXT_MUTED,
                    1,
                    FONT_LIGHT,
                );
            } else {
                unsafe { sys::clipBegin(ix + 0.004, ly + 0.004, iw - 0.008, lh - 0.008) };
                for (i, line) in rt.events_log.iter().skip(scroll).take(visible).enumerate() {
                    let row_y = ly + 0.010 + (i as f32) * 0.0245;
                    if i % 2 == 1 {
                        rect(ix + 0.004, row_y - 0.003, iw - 0.008, 0.023, 0xFFFFFF06);
                    }
                    text_f(line, ix + 0.010, row_y, 0.0114, log_line_color(line), 0, FONT_LIGHT);
                }
                unsafe { sys::clipEnd() };
            }
            if max_scroll > 0 {
                let bar_h = lh - 0.016;
                let thumb_h = (bar_h * (visible as f32 / total as f32)).max(0.028);
                let thumb_y = ly + 0.008 + (bar_h - thumb_h) * (scroll as f32 / max_scroll as f32);
                rect(ix + iw - 0.005, ly + 0.008, 0.0024, bar_h, 0xFFFFFF12);
                grad(ix + iw - 0.005, thumb_y, 0.0024, thumb_h, COL_ACCENT, COL_ACCENT_2, false, 0.001);
            }
        }

        MenuTab::Language => {
            draw_section_header(ix, cy, iw, tr(lang, "ЯЗЫК ИНТЕРФЕЙСА / INTERFACE LANGUAGE", "INTERFACE LANGUAGE / ЯЗЫК ИНТЕРФЕЙСА"));
            let r_h = 0.044;
            let r_gap = 0.052;
            let is_ru = lang == Language::Ru;
            let is_en = lang == Language::En;
            draw_menu_row(
                ix,
                cy + 0.024,
                iw,
                r_h,
                rt.cursor == 0,
                "Русский (RU)",
                RowRight::Toggle(is_ru),
                lang,
            );
            draw_menu_row(
                ix,
                cy + 0.024 + r_gap,
                iw,
                r_h,
                rt.cursor == 1,
                "English (EN)",
                RowRight::Toggle(is_en),
                lang,
            );

            let card_i_y = cy + 0.024 + r_gap * 2.0 + 0.020;
            draw_panel(ix, card_i_y, iw, 0.096, 0.008, COL_CARD_ALT, COL_BORDER_SOFT);
            text_f(
                tr(lang, "Мгновенное переключение", "Instant Switch"),
                ix + 0.014,
                card_i_y + 0.014,
                0.0135,
                COL_INFO,
                0,
                FONT_HEAD,
            );
            text_f(
                tr(
                    lang,
                    "Переводит меню, HUD, подсказки, уведомления и метки NPC.",
                    "Translates all menu tabs, HUD, hints, notifications and NPC tags.",
                ),
                ix + 0.014,
                card_i_y + 0.040,
                0.0118,
                COL_TEXT_DIM,
                0,
                FONT_UI,
            );
            text_f(
                tr(
                    lang,
                    "Выбор автоматически сохраняется в mods\\PulseArousal.ini ([General] language).",
                    "Your choice is automatically saved to mods\\PulseArousal.ini ([General] language).",
                ),
                ix + 0.014,
                card_i_y + 0.062,
                0.0115,
                COL_TEXT_MUTED,
                0,
                FONT_LIGHT,
            );
        }
    });

    // 5. Подсказка выбранного пункта + компактный подвал
    let hint_y = y + h - 0.072;
    draw_panel(ix, hint_y, iw, 0.032, 0.006, 0x111624CC, COL_BORDER_SOFT);
    text_f(row_hint(rt, lang), ix + 0.010, hint_y + 0.009, 0.0112, COL_TEXT_DIM, 0, FONT_LIGHT);

    text_f(
        tr(
            lang,
            "Q/E · PgUp/PgDn: вкладки   |   ↑/↓: выбор   |   ←/→: значение   |   Enter: действие   |   Esc: закрыть",
            "Q/E · PgUp/PgDn: tabs   |   ↑/↓: select   |   ←/→: adjust   |   Enter: action   |   Esc: close",
        ),
        x + w * 0.5,
        y + h - 0.028,
        0.0112,
        COL_TEXT_MUTED,
        1,
        FONT_UI,
    );
}