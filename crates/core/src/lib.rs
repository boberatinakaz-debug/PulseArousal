pub mod afterglow;
pub mod config;
pub mod engine;
pub mod exposure;
pub mod model;
pub mod store;
pub mod types;

pub use config::{Config, HeroProfile};
pub use engine::ArousalEngine;
pub use model::ActorState;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(zone: ZoneKind, hour: f32, game_min: f64, real_sec: f64) -> WorldContext {
        WorldContext { zone, hour, game_minutes: game_min, real_seconds: real_sec }
    }

    #[test]
    fn eligibility_filter_blocks_child_animal_dead() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let c = ctx(ZoneKind::Club, 23.0, 0.0, 1.0);
        eng.ensure_npc(1, ActorMeta { sex: Sex::Female, age: AgeGroup::Unknown, is_child: true, is_animal: false, is_dead: false }, &c);
        eng.ensure_npc(2, ActorMeta { sex: Sex::Other, age: AgeGroup::Unknown, is_child: false, is_animal: true, is_dead: false }, &c);
        eng.ensure_npc(3, ActorMeta { sex: Sex::Male, age: AgeGroup::Unknown, is_child: false, is_animal: false, is_dead: true }, &c);
        assert_eq!(eng.get(ActorKey::Npc(1)), 0.0);
        assert_eq!(eng.get(ActorKey::Npc(2)), 0.0);
        assert_eq!(eng.get(ActorKey::Npc(3)), 0.0);
    }

    #[test]
    fn idle_slow_grow_vs_freeze() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let start = eng.get(ActorKey::Hero(HeroId::Lucia));
        eng.tick_active_hero(HeroId::Lucia, &ctx(ZoneKind::Downtown, 10.0, 60.0, 10.0), 1.0, &[]);
        assert!(eng.get(ActorKey::Hero(HeroId::Lucia)) > start);

        let mut cfg_f = Config::default();
        cfg_f.idle_mode = IdleMode::Freeze;
        let mut eng_f = ArousalEngine::new(cfg_f, 0.0);
        let start_f = eng_f.get(ActorKey::Hero(HeroId::Lucia));
        eng_f.tick_active_hero(HeroId::Lucia, &ctx(ZoneKind::Downtown, 10.0, 60.0, 10.0), 1.0, &[]);
        assert_eq!(eng_f.get(ActorKey::Hero(HeroId::Lucia)), start_f);
    }

    #[test]
    fn adrenaline_pauses_growth() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let before = eng.get(ActorKey::Hero(HeroId::Jason));
        eng.set_adrenaline(ActorKey::Hero(HeroId::Jason), true);
        eng.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Club, 23.0, 120.0, 10.0), 1.0, &[]);
        assert_eq!(eng.get(ActorKey::Hero(HeroId::Jason)), before);
        assert!(eng.get_state(ActorKey::Hero(HeroId::Jason)).unwrap().last_breakdown.paused_by_adrenaline);
    }

    #[test]
    fn afterglow_depends_on_endurance_and_session_count() {
        let mut cfg = Config::default();
        cfg.jason.endurance_mult = 0.5;
        let mut weak = ArousalEngine::new(cfg, 0.0);
        weak.set(ActorKey::Hero(HeroId::Jason), 90.0, 1.0);
        let out_w1 = weak.trigger_release(ActorKey::Hero(HeroId::Jason), 1.0, 1.0, 10.0, 2.0).unwrap();
        let out_w2 = weak.trigger_release(ActorKey::Hero(HeroId::Jason), 1.0, 1.0, 30.0, 3.0).unwrap();
        assert!(out_w2.afterglow_min > out_w1.afterglow_min);

        let mut cfg_m = Config::default();
        cfg_m.jason.endurance_mult = 2.0;
        let mut machine = ArousalEngine::new(cfg_m, 0.0);
        machine.set(ActorKey::Hero(HeroId::Jason), 90.0, 1.0);
        let out_m = machine.trigger_release(ActorKey::Hero(HeroId::Jason), 1.0, 1.0, 10.0, 2.0).unwrap();
        assert!(out_m.afterglow_min < out_w1.afterglow_min);
        assert!(out_m.growth_mult > out_w1.growth_mult);
    }

    #[test]
    fn lazy_catch_up_advances_inactive_hero_and_libido() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let a0 = eng.get(ActorKey::Hero(HeroId::Lucia));
        let l0 = eng.get_state(ActorKey::Hero(HeroId::Lucia)).unwrap().libido;
        eng.catch_up_hero(HeroId::Lucia, 1440.0, 10.0);
        assert!(eng.get(ActorKey::Hero(HeroId::Lucia)) > a0);
        assert!(eng.get_state(ActorKey::Hero(HeroId::Lucia)).unwrap().libido > l0);
    }

    #[test]
    fn nearby_clothing_respects_gender_weights_and_overrides() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let obs_f = NpcObservation {
            key: ActorKey::Npc(10),
            meta: ActorMeta::adult_human(Sex::Female),
            slots: ClothingSlots { top_exposure: 20.0, bottom_exposure: 20.0, is_swimwear_or_underwear: false, override_tag: Some("bikini_micro".to_string()) },
            proximity: 1.0,
        };
        let obs_m = NpcObservation {
            key: ActorKey::Npc(11),
            meta: ActorMeta::adult_human(Sex::Male),
            slots: ClothingSlots { top_exposure: 100.0, bottom_exposure: 50.0, is_swimwear_or_underwear: true, override_tag: None },
            proximity: 1.0,
        };
        eng.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Downtown, 14.0, 60.0, 5.0), 1.0, &[obs_f, obs_m]);
        let bd = &eng.get_state(ActorKey::Hero(HeroId::Jason)).unwrap().last_breakdown;
        let f_d = bd.items.iter().find(|i| i.source == ImpulseSource::ExposureNearbyFemale).unwrap().delta;
        let m_d = bd.items.iter().find(|i| i.source == ImpulseSource::ExposureNearbyMale).unwrap().delta;
        assert!(f_d > m_d);
    }

    #[test]
    fn lru_evicts_old_crowd_but_keeps_pinned() {
        let mut cfg = Config::default();
        cfg.crowd_cache_cap = 8;
        let mut eng = ArousalEngine::new(cfg, 0.0);
        let c = ctx(ZoneKind::Street, 12.0, 0.0, 1.0);
        eng.ensure_npc(100, ActorMeta::adult_human(Sex::Female), &c);
        assert!(eng.store.pin(100));
        for i in 1..20 {
            eng.ensure_npc(i, ActorMeta::adult_human(Sex::Male), &c);
        }
        assert!(eng.store.crowd_len() <= 8);
        assert!(eng.get_state(ActorKey::Npc(100)).is_some());
    }

    #[test]
    fn dynamic_hud_modes_work() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        eng.set(ActorKey::Hero(HeroId::Lucia), 30.0, 10.0);
        assert!(eng.should_show_hud(ActorKey::Hero(HeroId::Lucia), 12.0, false));
        assert!(!eng.should_show_hud(ActorKey::Hero(HeroId::Lucia), 20.0, false));
        // Высокий уровень (>= dynamic_hud_sticky_threshold = 70%) в Dynamic виден всегда
        eng.set(ActorKey::Hero(HeroId::Lucia), 70.0, 10.0);
        assert!(eng.should_show_hud(ActorKey::Hero(HeroId::Lucia), 999.0, false));
        eng.set(ActorKey::Hero(HeroId::Lucia), 95.0, 10.0);
        assert!(eng.should_show_hud(ActorKey::Hero(HeroId::Lucia), 999.0, false));
        // Always виден всегда
        eng.config.hero_hud_mode = DisplayMode::Always;
        eng.set(ActorKey::Hero(HeroId::Lucia), 10.0, 10.0);
        assert!(eng.should_show_hud(ActorKey::Hero(HeroId::Lucia), 999.0, false));
        // Off не показывает ничего даже при 100% и фокусе
        eng.config.hero_hud_mode = DisplayMode::Off;
        eng.set(ActorKey::Hero(HeroId::Lucia), 100.0, 10.0);
        assert!(!eng.should_show_hud(ActorKey::Hero(HeroId::Lucia), 10.0, true));
        assert!(!eng.should_show_hud(ActorKey::Hero(HeroId::Lucia), 999.0, false));
    }

    #[test]
    fn age_group_affects_nearby_exposure() {
        let mk = |id, age| NpcObservation {
            key: ActorKey::Npc(id),
            meta: ActorMeta::adult_human_age(Sex::Female, age),
            slots: ClothingSlots { top_exposure: 85.0, bottom_exposure: 80.0, is_swimwear_or_underwear: true, override_tag: None },
            proximity: 1.0,
        };
        let mut eng_y = ArousalEngine::new(Config::default(), 0.0);
        eng_y.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Downtown, 14.0, 60.0, 5.0), 1.0, &[mk(1, AgeGroup::Young)]);
        let mut eng_o = ArousalEngine::new(Config::default(), 0.0);
        eng_o.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Downtown, 14.0, 60.0, 5.0), 1.0, &[mk(1, AgeGroup::Older)]);
        let dy = eng_y.get_state(ActorKey::Hero(HeroId::Jason)).unwrap().last_breakdown.items.iter().find(|i| i.source == ImpulseSource::ExposureNearbyFemale).unwrap().delta;
        let do_ = eng_o.get_state(ActorKey::Hero(HeroId::Jason)).unwrap().last_breakdown.items.iter().find(|i| i.source == ImpulseSource::ExposureNearbyFemale).unwrap().delta;
        assert!(dy > do_);
    }

    #[test]
    fn age_group_affects_npc_start_and_libido() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let c = ctx(ZoneKind::Club, 23.0, 0.0, 1.0);
        eng.ensure_npc(77, ActorMeta::adult_human_age(Sex::Female, AgeGroup::Young), &c);
        eng.ensure_npc(78, ActorMeta::adult_human_age(Sex::Female, AgeGroup::Older), &c);
        let ly = eng.get_state(ActorKey::Npc(77)).unwrap().libido;
        let lo = eng.get_state(ActorKey::Npc(78)).unwrap().libido;
        assert!(ly > lo);
    }

    #[test]
    fn approach_chance_reflects_arousal_afterglow_and_adrenaline() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let c = ctx(ZoneKind::Beach, 16.0, 10.0, 1.0);
        eng.ensure_npc(50, ActorMeta::adult_human(Sex::Female), &c);
        let nk = ActorKey::Npc(50);

        eng.set(nk, 10.0, 1.0);
        let low = eng.evaluate_approach_chance(HeroId::Jason, nk, ZoneKind::Street).unwrap();

        eng.set(nk, 90.0, 2.0);
        eng.set(ActorKey::Hero(HeroId::Jason), 80.0, 2.0);
        let high = eng.evaluate_approach_chance(HeroId::Jason, nk, ZoneKind::Beach).unwrap();
        assert!(high > low);

        eng.trigger_release(nk, 1.0, 1.0, 10.0, 3.0);
        let after = eng.evaluate_approach_chance(HeroId::Jason, nk, ZoneKind::Beach).unwrap();
        assert!(after < high);

        eng.set_adrenaline(ActorKey::Hero(HeroId::Jason), true);
        assert!(eng.evaluate_approach_chance(HeroId::Jason, nk, ZoneKind::Beach).is_none());
    }

    #[test]
    fn high_intensity_release_preserves_residual_difference() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let c = ctx(ZoneKind::Private, 22.0, 10.0, 1.0);
        eng.ensure_npc(99, ActorMeta::adult_human(Sex::Female), &c);
        let nk = ActorKey::Npc(99);
        eng.set(ActorKey::Hero(HeroId::Jason), 80.0, 1.0);
        eng.set(nk, 80.0, 1.0);

        eng.trigger_release(ActorKey::Hero(HeroId::Jason), 2.0, 1.2, 10.0, 2.0);
        eng.trigger_release(nk, 2.0, 0.85, 10.0, 2.0);

        let a_hero = eng.get(ActorKey::Hero(HeroId::Jason));
        let a_npc = eng.get(nk);
        assert!(a_hero > 5.0 && a_npc > 5.0);
        assert!((a_hero - a_npc).abs() > 2.0);
    }

    #[test]
    fn high_arousal_taper_slows_growth_and_caps_passive_at_88() {
        let mut eng_low = ArousalEngine::new(Config::default(), 0.0);
        eng_low.set(ActorKey::Hero(HeroId::Jason), 20.0, 1.0);
        eng_low.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Downtown, 14.0, 60.0, 10.0), 1.0, &[]);
        let d_low = eng_low.get(ActorKey::Hero(HeroId::Jason)) - 20.0;

        let mut eng_high = ArousalEngine::new(Config::default(), 0.0);
        eng_high.set(ActorKey::Hero(HeroId::Jason), 70.0, 1.0);
        eng_high.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Downtown, 14.0, 60.0, 10.0), 1.0, &[]);
        let d_high = eng_high.get(ActorKey::Hero(HeroId::Jason)) - 70.0;

        assert!(d_high < d_low * 0.5, "expected high arousal passive growth ({d_high}) < 0.5 * low ({d_low})");

        let mut eng_cap = ArousalEngine::new(Config::default(), 0.0);
        eng_cap.set(ActorKey::Hero(HeroId::Jason), 86.0, 1.0);
        for step in 1..=20 {
            eng_cap.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Downtown, 14.0, (step as f64) * 60.0, step as f64), 1.0, &[]);
        }
        assert!(eng_cap.get(ActorKey::Hero(HeroId::Jason)) <= 88.01);
    }

    #[test]
    fn stimuli_can_break_through_to_100() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        eng.set(ActorKey::Hero(HeroId::Jason), 88.0, 1.0);
        let obs = NpcObservation {
            key: ActorKey::Npc(501),
            meta: ActorMeta::adult_human(Sex::Female),
            slots: ClothingSlots { top_exposure: 90.0, bottom_exposure: 90.0, is_swimwear_or_underwear: true, override_tag: Some("bikini_micro".to_string()) },
            proximity: 1.0,
        };
        for step in 1..=4 {
            eng.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Club, 23.0, (step as f64) * 60.0, step as f64), 1.0, &[obs.clone()]);
        }
        assert!(eng.get(ActorKey::Hero(HeroId::Jason)) > 95.0);
    }

    #[test]
    fn peak_impatience_accumulates_at_90_plus_and_resets_on_release() {
        let mut eng = ArousalEngine::new(Config::default(), 0.0);
        let hk = ActorKey::Hero(HeroId::Jason);
        eng.set(hk, 95.0, 1.0);
        eng.tick_active_hero(HeroId::Jason, &ctx(ZoneKind::Street, 14.0, 1.0, 2.0), 12.5, &[]);
        let imp = eng.get_state(hk).unwrap().peak_impatience_sec;
        assert!((imp - 12.5).abs() < 0.01);

        eng.trigger_release(hk, 1.0, 1.0, 2.0, 3.0);
        assert_eq!(eng.get_state(hk).unwrap().peak_impatience_sec, 0.0);
    }
}
