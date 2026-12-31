use crate::afterglow::{apply_release, ReleaseOutcome};
use crate::config::Config;
use crate::exposure::{contrast_factor, score_clothing, zone_base_norm, zone_env_rate_per_hour};
use crate::model::ActorState;
use crate::store::Store;
use crate::types::{
    ActorKey, ActorMeta, AgeGroup, ArousalEvent, DisplayMode, HeroId, IdleMode, ImpulseSource,
    NpcObservation, Sex, SourceDelta, Stage, TickBreakdown, WorldContext, ZoneKind,
};

pub struct ArousalEngine {
    pub config: Config,
    pub store: Store,
    events: Vec<ArousalEvent>,
}

impl ArousalEngine {
    pub fn new(config: Config, now_game_min: f64) -> Self {
        let store = Store::new(&config, now_game_min);
        Self {
            config,
            store,
            events: Vec::new(),
        }
    }

    pub fn drain_events(&mut self) -> Vec<ArousalEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn get(&self, key: ActorKey) -> f32 {
        self.store
            .get(key)
            .filter(|s| s.meta.is_eligible())
            .map(|s| s.arousal)
            .unwrap_or(0.0)
    }

    pub fn get_stage(&self, key: ActorKey) -> Stage {
        self.store.get(key).map(|s| s.stage()).unwrap_or(Stage::Calm)
    }

    pub fn get_state(&self, key: ActorKey) -> Option<&ActorState> {
        self.store.get(key)
    }

    pub fn set(&mut self, key: ActorKey, val: f32, real_sec: f64) {
        let Some(st) = self.store.get_mut(key) else {
            return;
        };
        if !st.meta.is_eligible() {
            return;
        }
        let old_stage = st.stage();
        let new_val = val.clamp(0.0, 100.0);
        if new_val >= 50.0 && st.afterglow_remaining_min > 0.0 {
            st.afterglow_remaining_min = 0.0;
            st.afterglow_growth_mult = 1.0;
        }
        if new_val < 80.0 {
            st.peak_impatience_sec = 0.0;
        }
        if (new_val - st.arousal).abs() > 0.001 {
            st.arousal = new_val;
            st.last_change_real_sec = real_sec;
            let new_stage = st.stage();
            if new_stage != old_stage {
                self.events.push(ArousalEvent::StageChanged {
                    actor: key,
                    old: old_stage,
                    new: new_stage,
                });
                if new_stage == Stage::Peak {
                    self.events.push(ArousalEvent::PeakReached { actor: key });
                }
            }
        }
    }

    pub fn mod_external(&mut self, key: ActorKey, delta: f32, real_sec: f64) {
        let cur = self.get(key);
        self.set(key, cur + delta, real_sec);
        if let Some(st) = self.store.get_mut(key) {
            if st.meta.is_eligible() {
                st.last_breakdown.items.push(SourceDelta {
                    source: ImpulseSource::External,
                    delta,
                });
                st.last_breakdown.total_delta += delta;
            }
        }
    }

    pub fn set_adrenaline(&mut self, key: ActorKey, active: bool) {
        let tail = self.config.adrenaline_tail_sec;
        let Some(st) = self.store.get_mut(key) else {
            return;
        };
        let was_paused = st.is_adrenaline_paused();
        if st.adrenaline_active && !active {
            st.adrenaline_tail_sec = tail;
        }
        st.adrenaline_active = active;
        let now_paused = st.is_adrenaline_paused();
        if was_paused != now_paused {
            self.events.push(ArousalEvent::AdrenalineStateChanged {
                actor: key,
                paused: now_paused,
            });
        }
    }

    /// Вероятность согласия NPC на подкат игрока (0.05..0.95).
    /// Возвращает None при невозможности (неподходящий NPC, бой/розыск).
    pub fn evaluate_approach_chance(
        &self,
        hero: HeroId,
        npc_key: ActorKey,
        zone: ZoneKind,
    ) -> Option<f32> {
        let h_st = self.store.hero(hero);
        let n_st = self.store.get(npc_key)?;
        if !n_st.meta.is_eligible() {
            return None;
        }
        if h_st.is_adrenaline_paused() || n_st.is_adrenaline_paused() {
            return None;
        }
        let prof = self.config.hero(hero);
        let sex_w = match n_st.meta.sex {
            Sex::Male => prof.nearby_male_weight,
            Sex::Female => prof.nearby_female_weight,
            Sex::Other => 0.75,
        };
        let zone_bonus = match zone {
            ZoneKind::Beach | ZoneKind::Club => 0.12,
            ZoneKind::Private => 0.14,
            ZoneKind::Downtown => -0.15,
            ZoneKind::Street => 0.0,
        };
        let mut chance = 0.08
            + (n_st.arousal / 100.0) * 0.72
            + (h_st.arousal / 100.0) * 0.14
            + zone_bonus;
        chance *= sex_w.clamp(0.40, 1.35);
        if n_st.in_afterglow() {
            chance *= 0.25;
        }
        Some(chance.clamp(0.05, 0.95))
    }

    pub fn trigger_release(
        &mut self,
        key: ActorKey,
        intensity: f32,
        endurance_stat: f32,
        now_game_min: f64,
        real_sec: f64,
    ) -> Option<ReleaseOutcome> {
        let hero_prof = match key {
            ActorKey::Hero(h) => Some(self.config.hero(h).clone()),
            ActorKey::Npc(_) => None,
        };
        let cfg_snapshot = self.config.clone();
        let st = self.store.get_mut(key)?;
        if !st.meta.is_eligible() {
            return None;
        }
        let old_stage = st.stage();
        let out = apply_release(
            st,
            &cfg_snapshot,
            hero_prof.as_ref(),
            intensity,
            endurance_stat,
            now_game_min,
        );
        st.last_change_real_sec = real_sec;
        st.peak_impatience_sec = 0.0;
        let new_stage = st.stage();

        self.events.push(ArousalEvent::Released {
            actor: key,
            intensity,
            drop_amount: out.drop_amount,
            afterglow_min: out.afterglow_min,
            session_count: out.session_count,
        });
        if new_stage != old_stage {
            self.events.push(ArousalEvent::StageChanged {
                actor: key,
                old: old_stage,
                new: new_stage,
            });
        }
        Some(out)
    }

    /// Лениво создаёт состояние случайного NPC с учётом контекста места/времени и редкого пика.
    pub fn ensure_npc(
        &mut self,
        id: u64,
        meta: ActorMeta,
        ctx: &WorldContext,
    ) -> &ActorState {
        if !self.store.pinned.contains_key(&id) && self.store.get(ActorKey::Npc(id)).is_none() {
            let (start_val, reason) = if !meta.is_eligible() {
                (0.0, "ineligible")
            } else {
                sample_npc_start(id, meta.age, ctx.zone, ctx.hour, self.config.npc_rare_peak_chance)
            };
            let st = ActorState::new(meta, start_val, meta.age.base_libido(), ctx.game_minutes, reason);
            self.store.insert_crowd(id, st);
        }
        self.store.get(ActorKey::Npc(id)).expect("npc inserted")
    }

    /// Тик активного героя с полным раскладом источников (одежда самого героя НЕ учитывается).
    pub fn tick_active_hero(
        &mut self,
        hero: HeroId,
        ctx: &WorldContext,
        dt_real_sec: f32,
        nearby: &[NpcObservation],
    ) {
        let key = ActorKey::Hero(hero);
        let prof = self.config.hero(hero).clone();
        let dt_min = (ctx.game_minutes - self.store.hero(hero).last_updated_game_min).max(0.0) as f32;
        let dt_hours = dt_min / 60.0;

        let mut breakdown = TickBreakdown::default();

        // Считаем вклад одежды NPC рядом заранее (чтобы не держать лишний borrow).
        let z_norm = zone_base_norm(ctx.zone, ctx.hour);
        let env_rate = zone_env_rate_per_hour(ctx.zone, ctx.hour);
        let mut male_exp_sum = 0.0_f32;
        let mut female_exp_sum = 0.0_f32;

        for obs in nearby {
            if !obs.meta.is_eligible() {
                continue;
            }
            let skin = score_clothing(&obs.slots, obs.meta.sex, &self.config.clothing_overrides);
            let age_w = match obs.meta.age { AgeGroup::Young => prof.age_young_weight, AgeGroup::Middle => prof.age_middle_weight, AgeGroup::Older => prof.age_older_weight, AgeGroup::Unknown => prof.age_unknown_weight };
            let c = contrast_factor(skin, z_norm) * obs.proximity.clamp(0.0, 1.0) * age_w;
            match obs.meta.sex {
                Sex::Male => male_exp_sum += c,
                Sex::Female => female_exp_sum += c,
                Sex::Other => {
                    male_exp_sum += c * 0.5;
                    female_exp_sum += c * 0.5;
                }
            }
        }

        let max_near = self.config.max_nearby_exposure_rate_per_hour;
        let male_rate = (male_exp_sum * 6.5 * prof.nearby_male_weight).min(max_near);
        let female_rate = (female_exp_sum * 6.5 * prof.nearby_female_weight).min(max_near);

        let st = self.store.hero_mut(hero);
        let was_paused = st.is_adrenaline_paused();
        if !st.adrenaline_active && st.adrenaline_tail_sec > 0.0 {
            st.adrenaline_tail_sec = (st.adrenaline_tail_sec - dt_real_sec.max(0.0)).max(0.0);
        }
        let paused = st.is_adrenaline_paused();
        st.last_updated_game_min = ctx.game_minutes;

        // Обновляем сброс окна усталости сессии.
        if let Some(last_rel) = st.last_release_game_min {
            if (ctx.game_minutes - last_rel) > self.config.session_window_min {
                st.session_count = 0;
            }
        }

        // Обновляем остаток afterglow (идёт даже при адреналине).
        if st.afterglow_remaining_min > 0.0 && dt_min > 0.0 {
            st.afterglow_remaining_min = (st.afterglow_remaining_min - dt_min).max(0.0);
            if st.afterglow_remaining_min == 0.0 {
                st.afterglow_growth_mult = 1.0;
            }
        }

        // Живое либидо медленно растёт во время воздержания.
        if dt_hours > 0.0 && !st.in_afterglow() {
            let grow_l = (prof.libido_grow_per_day / 24.0) * dt_hours;
            st.libido = (st.libido + grow_l).clamp(prof.min_libido, prof.max_libido);
        }

        if was_paused != paused {
            self.events.push(ArousalEvent::AdrenalineStateChanged { actor: key, paused });
        }

        if paused {
            breakdown.paused_by_adrenaline = true;
            breakdown.items.push(SourceDelta {
                source: ImpulseSource::AdrenalinePause,
                delta: 0.0,
            });
            st.last_breakdown = breakdown;
            return;
        }

        let has_external_triggers = env_rate > 0.01 || male_rate > 0.01 || female_rate > 0.01;
        let libido_mult = (st.libido / 50.0).clamp(0.25, 2.5);
        let afterglow_mult = if st.in_afterglow() {
            breakdown.in_afterglow = true;
            st.afterglow_growth_mult
        } else {
            1.0
        };
        let p_mult = passive_taper_mult(st.arousal, self.config.high_arousal_taper_enabled);
        let s_mult = stimulus_taper_mult(st.arousal, self.config.high_arousal_taper_enabled);

        let mut total = 0.0_f32;
        if self.config.idle_mode == IdleMode::SlowGrow || has_external_triggers {
            let mut d_time = self.config.base_grow_per_game_hour * libido_mult * afterglow_mult * p_mult * dt_hours;
            if self.config.high_arousal_taper_enabled
                && self.config.hard_peak_requires_stimulus
                && !has_external_triggers
            {
                const PASSIVE_CAP: f32 = 88.0;
                if st.arousal >= PASSIVE_CAP {
                    d_time = 0.0;
                } else if st.arousal + d_time > PASSIVE_CAP {
                    d_time = (PASSIVE_CAP - st.arousal).max(0.0);
                }
            }
            if d_time > 0.0001 {
                breakdown.items.push(SourceDelta { source: ImpulseSource::Time, delta: d_time });
                total += d_time;
            }
        }
        if env_rate > 0.01 {
            let d_env = env_rate * libido_mult * afterglow_mult * s_mult * dt_hours;
            breakdown.items.push(SourceDelta { source: ImpulseSource::Env, delta: d_env });
            total += d_env;
        }
        if male_rate > 0.01 {
            let d_m = male_rate * libido_mult * afterglow_mult * s_mult * dt_hours;
            breakdown.items.push(SourceDelta { source: ImpulseSource::ExposureNearbyMale, delta: d_m });
            total += d_m;
        }
        if female_rate > 0.01 {
            let d_f = female_rate * libido_mult * afterglow_mult * s_mult * dt_hours;
            breakdown.items.push(SourceDelta { source: ImpulseSource::ExposureNearbyFemale, delta: d_f });
            total += d_f;
        }
        if breakdown.in_afterglow {
            breakdown.items.push(SourceDelta {
                source: ImpulseSource::Afterglow,
                delta: 0.0,
            });
        }

        let old_stage = st.stage();
        let next_arousal = (st.arousal + total).clamp(0.0, 100.0);
        let actual_delta = next_arousal - st.arousal;
        st.arousal = next_arousal;
        if st.arousal >= 90.0 {
            st.peak_impatience_sec = (st.peak_impatience_sec + dt_real_sec.max(0.0)).min(3600.0);
        } else if st.arousal < 85.0 && st.peak_impatience_sec > 0.0 {
            st.peak_impatience_sec = (st.peak_impatience_sec - dt_real_sec.max(0.0) * 2.0).max(0.0);
        }
        breakdown.total_delta = actual_delta;
        let old_arousal = next_arousal - actual_delta;
        let crossed_step = ((old_arousal / 4.0).floor() as i32) != ((next_arousal / 4.0).floor() as i32);
        let stage_changed = Stage::from_value(old_arousal) != Stage::from_value(next_arousal);
        if crossed_step || stage_changed || actual_delta.abs() >= 2.0 || (was_paused != paused) {
            st.last_change_real_sec = ctx.real_seconds;
        }
        st.last_breakdown = breakdown;

        let new_stage = st.stage();
        if new_stage != old_stage {
            self.events.push(ArousalEvent::StageChanged {
                actor: key,
                old: old_stage,
                new: new_stage,
            });
            if new_stage == Stage::Peak {
                self.events.push(ArousalEvent::PeakReached { actor: key });
            }
        }
    }

    /// Ленивый пересчёт неактивного героя по прошедшему времени dt (без фонового тика).
    pub fn catch_up_hero(&mut self, hero: HeroId, now_game_min: f64, real_sec: f64) {
        let key = ActorKey::Hero(hero);
        let prof = self.config.hero(hero).clone();
        let st = self.store.hero_mut(hero);
        let mut dt_min = (now_game_min - st.last_updated_game_min).max(0.0) as f32;
        if dt_min <= 0.001 {
            return;
        }

        let old_stage = st.stage();
        let mut breakdown = TickBreakdown::default();
        let mut total_delta = 0.0_f32;

        // 1. Сначала расходуем оставшийся afterglow (если был).
        if st.afterglow_remaining_min > 0.0 {
            let spent = dt_min.min(st.afterglow_remaining_min);
            let h_spent = spent / 60.0;
            let p_mult = passive_taper_mult(st.arousal, self.config.high_arousal_taper_enabled);
            let mult = (st.libido / 50.0).clamp(0.25, 2.5) * st.afterglow_growth_mult * p_mult;
            if self.config.idle_mode == IdleMode::SlowGrow {
                let mut d = self.config.base_grow_per_game_hour * mult * h_spent;
                if self.config.high_arousal_taper_enabled && self.config.hard_peak_requires_stimulus {
                    if st.arousal >= 88.0 {
                        d = 0.0;
                    } else if st.arousal + d > 88.0 {
                        d = (88.0 - st.arousal).max(0.0);
                    }
                }
                total_delta += d;
            }
            st.afterglow_remaining_min -= spent;
            if st.afterglow_remaining_min <= 0.001 {
                st.afterglow_remaining_min = 0.0;
                st.afterglow_growth_mult = 1.0;
            }
            dt_min -= spent;
        }

        // 2. Затем обычный пересчёт оставшегося времени (подшагами по <= 15 мин для нелинейного замедления).
        if dt_min > 0.0 && self.config.idle_mode == IdleMode::SlowGrow {
            let mut rem = dt_min;
            let mut cur_a = (st.arousal + total_delta).clamp(0.0, 100.0);
            let mut cur_libido = st.libido;
            while rem > 0.0001 {
                let step_min = rem.min(15.0);
                let h_step = step_min / 60.0;
                cur_libido = (cur_libido + (prof.libido_grow_per_day / 24.0) * h_step)
                    .clamp(prof.min_libido, prof.max_libido);
                let libido_mult = (cur_libido / 50.0).clamp(0.25, 2.5);
                let p_mult = passive_taper_mult(cur_a, self.config.high_arousal_taper_enabled);
                let mut step_delta = self.config.base_grow_per_game_hour * libido_mult * p_mult * h_step;
                if self.config.high_arousal_taper_enabled && self.config.hard_peak_requires_stimulus {
                    if cur_a >= 88.0 {
                        step_delta = 0.0;
                    } else if cur_a + step_delta > 88.0 {
                        step_delta = (88.0 - cur_a).max(0.0);
                    }
                }
                cur_a = (cur_a + step_delta).clamp(0.0, 100.0);
                total_delta += step_delta;
                rem -= step_min;
            }
            st.libido = cur_libido;
        } else if dt_min > 0.0 {
            let h_rest = dt_min / 60.0;
            st.libido = (st.libido + (prof.libido_grow_per_day / 24.0) * h_rest)
                .clamp(prof.min_libido, prof.max_libido);
        }

        if let Some(last_rel) = st.last_release_game_min {
            if (now_game_min - last_rel) > self.config.session_window_min {
                st.session_count = 0;
            }
        }

        st.last_updated_game_min = now_game_min;
        let next_arousal = (st.arousal + total_delta).clamp(0.0, 100.0);
        let actual = next_arousal - st.arousal;
        st.arousal = next_arousal;
        breakdown.total_delta = actual;
        breakdown.in_afterglow = st.in_afterglow();
        breakdown.items.push(SourceDelta {
            source: ImpulseSource::Time,
            delta: actual,
        });
        st.last_breakdown = breakdown;
        if actual.abs() > 0.001 {
            st.last_change_real_sec = real_sec;
        }

        let new_stage = st.stage();
        if new_stage != old_stage {
            self.events.push(ArousalEvent::StageChanged {
                actor: key,
                old: old_stage,
                new: new_stage,
            });
            if new_stage == Stage::Peak {
                self.events.push(ArousalEvent::PeakReached { actor: key });
            }
        }
    }

    /// Проверяет видимость индикатора в соответствии с 3 режимами (Always / Off / Dynamic).
    pub fn should_show_hud(&self, key: ActorKey, now_real_sec: f64, is_focused: bool) -> bool {
        let mode = match key {
            ActorKey::Hero(_) => self.config.hero_hud_mode,
            ActorKey::Npc(_) => self.config.npc_hud_mode,
        };
        match mode {
            DisplayMode::Off => false,
            DisplayMode::Always => true,
            DisplayMode::Dynamic => {
                let Some(st) = self.store.get(key) else {
                    return false;
                };
                if !st.meta.is_eligible() {
                    return false;
                }
                if is_focused || st.in_afterglow() || st.is_adrenaline_paused() {
                    return true;
                }
                if st.arousal >= self.config.dynamic_hud_sticky_threshold {
                    return true;
                }
                (now_real_sec - st.last_change_real_sec) <= self.config.dynamic_hud_hold_sec
            }
        }
    }
}

pub fn passive_taper_mult(arousal: f32, enabled: bool) -> f32 {
    if !enabled {
        return 1.0;
    }
    if arousal >= 85.0 {
        0.05
    } else if arousal >= 65.0 {
        0.30
    } else {
        1.0
    }
}

pub fn stimulus_taper_mult(arousal: f32, enabled: bool) -> f32 {
    if !enabled {
        return 1.0;
    }
    if arousal >= 85.0 {
        0.35
    } else if arousal >= 65.0 {
        0.65
    } else {
        1.0
    }
}

fn hash_unit(seed: u64) -> f32 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 40) as f32) / ((1u64 << 24) as f32)
}

fn sample_npc_start(id: u64, age: AgeGroup, zone: ZoneKind, hour: f32, rare_peak_chance: f32) -> (f32, &'static str) {
    let r_rare = hash_unit(id ^ 0xA1B2_C3D4);
    let r_base = hash_unit(id ^ 0x55AA_1234);
    if r_rare < (rare_peak_chance * age.peak_mult()).clamp(0.0, 1.0) {
        return (88.0 + r_base * 12.0, "rare_peak");
    }
    let h = hour.rem_euclid(24.0);
    let is_night = h >= 21.0 || h < 5.0;
    let (lo, hi, reason) = match (zone, is_night) {
        (ZoneKind::Club, true) => (35.0, 78.0, "club_night"),
        (ZoneKind::Club, false) => (15.0, 45.0, "club_day"),
        (ZoneKind::Beach, false) => (15.0, 52.0, "beach_day"),
        (ZoneKind::Beach, true) => (20.0, 60.0, "beach_night"),
        (ZoneKind::Private, _) => (10.0, 40.0, "private"),
        (ZoneKind::Downtown, _) => (2.0, 24.0, "downtown"),
        (ZoneKind::Street, true) => (10.0, 42.0, "street_night"),
        (ZoneKind::Street, false) => (2.0, 26.0, "street_day"),
    };
    (((lo + r_base * (hi - lo)) * age.start_mult()).clamp(0.0, 100.0), reason)
}


