use std::collections::HashMap;
use crate::types::{ClothingSlots, Sex, ZoneKind};

/// Что считается "нормой" открытости одежды в текущей зоне и часе суток (0..100).
pub fn zone_base_norm(zone: ZoneKind, hour: f32) -> f32 {
    let h = hour.rem_euclid(24.0);
    let is_night = h >= 21.0 || h < 5.0;
    match zone {
        ZoneKind::Beach => {
            if is_night { 42.0 } else { 70.0 }
        }
        ZoneKind::Club => {
            if is_night { 58.0 } else { 40.0 }
        }
        ZoneKind::Street => {
            if is_night { 30.0 } else { 22.0 }
        }
        ZoneKind::Downtown => 15.0,
        ZoneKind::Private => 65.0,
    }
}

/// Пассивный вклад самой локации и времени суток (ед. за игровой час).
pub fn zone_env_rate_per_hour(zone: ZoneKind, hour: f32) -> f32 {
    let h = hour.rem_euclid(24.0);
    let is_night = h >= 20.0 || h < 5.0;
    match zone {
        ZoneKind::Club => if is_night { 5.0 } else { 1.5 },
        ZoneKind::Beach => if is_night { 1.2 } else { 2.5 },
        ZoneKind::Private => if is_night { 1.5 } else { 0.3 },
        ZoneKind::Street => if is_night { 0.6 } else { 0.0 },
        ZoneKind::Downtown => 0.0,
    }
}

/// Оценка фактической открытости одежды педа (0..100) с учётом словаря переопределений.
pub fn score_clothing(slots: &ClothingSlots, sex: Sex, overrides: &HashMap<String, f32>) -> f32 {
    if let Some(tag) = &slots.override_tag {
        if let Some(val) = overrides.get(tag) {
            return val.clamp(0.0, 100.0);
        }
    }

    let (top_w, bot_w) = match sex {
        Sex::Female => (0.55, 0.45),
        Sex::Male => (0.35, 0.65),
        Sex::Other => (0.45, 0.55),
    };
    let mut base = (slots.top_exposure.clamp(0.0, 100.0) * top_w)
        + (slots.bottom_exposure.clamp(0.0, 100.0) * bot_w);
    if slots.is_swimwear_or_underwear {
        base = base.max(72.0);
    }
    base.clamp(0.0, 100.0)
}

/// Контрастный вклад одежды одного NPC относительно нормы места (0.0..1.5).
pub fn contrast_factor(skin_exposure: f32, zone_norm: f32) -> f32 {
    let base_visual = skin_exposure * 0.006;
    let excess = (skin_exposure - zone_norm).max(0.0) * 0.012;
    (base_visual + excess).clamp(0.0, 1.5)
}
