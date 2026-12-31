use std::collections::HashMap;
use crate::types::{DisplayMode, HeroId, IdleMode, Language};

#[derive(Clone, Debug)]
pub struct HeroProfile {
    pub initial_libido: f32,
    pub min_libido: f32,
    pub max_libido: f32,
    pub libido_grow_per_day: f32,
    pub libido_dip_per_release: f32,
    pub endurance_mult: f32,
    pub nearby_male_weight: f32,
    pub nearby_female_weight: f32,
    pub age_young_weight: f32,
    pub age_middle_weight: f32,
    pub age_older_weight: f32,
    pub age_unknown_weight: f32,
}

impl Default for HeroProfile {
    fn default() -> Self {
        Self {
            initial_libido: 50.0,
            min_libido: 20.0,
            max_libido: 100.0,
            libido_grow_per_day: 5.0,
            libido_dip_per_release: 3.5,
            endurance_mult: 1.0,
            nearby_male_weight: 1.0,
            nearby_female_weight: 1.0,
            age_young_weight: 1.20,
            age_middle_weight: 0.85,
            age_older_weight: 0.35,
            age_unknown_weight: 1.00,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub menu_vk: u32,
    pub idle_mode: IdleMode,
    pub hero_hud_mode: DisplayMode,
    pub npc_hud_mode: DisplayMode,
    pub dynamic_hud_hold_sec: f64,
    pub dynamic_hud_sticky_threshold: f32,
    pub base_grow_per_game_hour: f32,
    pub max_nearby_exposure_rate_per_hour: f32,
    pub adrenaline_tail_sec: f32,
    pub base_afterglow_min: f32,
    pub session_window_min: f64,
    pub npc_rare_peak_chance: f32,
    pub crowd_cache_cap: usize,
    pub partner_calls_enabled: bool,
    pub partner_call_cooldown_hours: f32,
    pub mutual_enabled: bool,
    pub mutual_chance: f32,
    pub npc_overhead_debug: bool,
    pub approach_vk: u32,
    pub high_arousal_taper_enabled: bool,
    pub hard_peak_requires_stimulus: bool,
    pub peak_fx_enabled: bool,
    pub npc_initiative_enabled: bool,
    pub npc_initiative_min_arousal: f32,
    pub npc_flirt_enabled: bool,
    pub hero_hud_show_percent: bool,
    pub auto_exit_scene_on_limit: bool,
    pub language: Language,
    pub lucia: HeroProfile,
    pub jason: HeroProfile,
    pub clothing_overrides: HashMap<String, f32>,
}

impl Config {
    pub fn hero(&self, id: HeroId) -> &HeroProfile {
        match id {
            HeroId::Lucia => &self.lucia,
            HeroId::Jason => &self.jason,
        }
    }

    pub fn hero_mut(&mut self, id: HeroId) -> &mut HeroProfile {
        match id {
            HeroId::Lucia => &mut self.lucia,
            HeroId::Jason => &mut self.jason,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let lucia = HeroProfile {
            initial_libido: 50.0,
            nearby_male_weight: 1.0,
            nearby_female_weight: 0.45,
            ..HeroProfile::default()
        };
        let jason = HeroProfile {
            initial_libido: 55.0,
            nearby_male_weight: 0.25,
            nearby_female_weight: 1.15,
            ..HeroProfile::default()
        };

        let mut clothing_overrides = HashMap::new();
        clothing_overrides.insert("bikini_micro".to_string(), 92.0);
        clothing_overrides.insert("bikini".to_string(), 80.0);
        clothing_overrides.insert("swim_trunks".to_string(), 55.0);
        clothing_overrides.insert("club_dress_short".to_string(), 62.0);
        clothing_overrides.insert("lingerie".to_string(), 88.0);
        clothing_overrides.insert("suit".to_string(), 5.0);

        Self {
            menu_vk: 0xDD, // Ъ (])
            idle_mode: IdleMode::SlowGrow,
            hero_hud_mode: DisplayMode::Dynamic,
            npc_hud_mode: DisplayMode::Dynamic,
            dynamic_hud_hold_sec: 4.5,
            dynamic_hud_sticky_threshold: 70.0,
            base_grow_per_game_hour: 2.4,
            max_nearby_exposure_rate_per_hour: 10.0,
            adrenaline_tail_sec: 8.0,
            base_afterglow_min: 90.0,
            session_window_min: 240.0,
            npc_rare_peak_chance: 0.03,
            crowd_cache_cap: 128,
            partner_calls_enabled: true,
            partner_call_cooldown_hours: 12.0,
            mutual_enabled: true,
            mutual_chance: 0.25,
            npc_overhead_debug: true,
            approach_vk: 0x4A, // J
            high_arousal_taper_enabled: true,
            hard_peak_requires_stimulus: true,
            peak_fx_enabled: true,
            npc_initiative_enabled: true,
            npc_initiative_min_arousal: 88.0,
            npc_flirt_enabled: true,
            hero_hud_show_percent: true,
            auto_exit_scene_on_limit: true,
            language: Language::Ru,
            lucia,
            jason,
            clothing_overrides,
        }
    }
}
