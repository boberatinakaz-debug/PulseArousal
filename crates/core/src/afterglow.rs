use crate::config::{Config, HeroProfile};
use crate::model::ActorState;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReleaseOutcome {
    pub drop_amount: f32,
    pub afterglow_min: f32,
    pub growth_mult: f32,
    pub session_count: u32,
}

/// Умная разрядка: учитывает интенсивность сцены, количество раз подряд и выносливость.
/// "Слабенький" (низкий endurance) уходит в глубокий длинный откат; "секс-машина" — мягко и быстро восстанавливается.
pub fn apply_release(
    state: &mut ActorState,
    cfg: &Config,
    hero_profile: Option<&HeroProfile>,
    intensity: f32,
    endurance_stat: f32,
    now_game_min: f64,
) -> ReleaseOutcome {
    let int = intensity.clamp(0.2, 3.0);
    let end_mult = hero_profile.map(|p| p.endurance_mult).unwrap_or(1.0);
    let endurance = (endurance_stat.clamp(0.2, 2.5) * end_mult).clamp(0.25, 3.0);

    // Окно серии разрядок подряд.
    let continuing_session = match state.last_release_game_min {
        Some(prev) => (now_game_min - prev) <= cfg.session_window_min && now_game_min >= prev,
        None => false,
    };
    if continuing_session {
        state.session_count = state.session_count.saturating_add(1);
    } else {
        state.session_count = 1;
    }

    let fatigue_factor = 1.0 + ((state.session_count.saturating_sub(1)) as f32 * 0.45);
    let raw_load = int * fatigue_factor;

    // Глубина спада: гладкая кривая насыщения, чтобы высокая интенсивность не схлопывала обоих в 0%.
    // Сильная выносливость и пол дают естественную асимметрию остаточного тонуса.
    let load_norm = (raw_load / endurance.sqrt()).clamp(0.2, 4.0);
    let base_drop = 1.0 - (-0.85 * load_norm).exp();
    let sex_bias = match state.meta.sex {
        crate::types::Sex::Female => 0.05,
        crate::types::Sex::Male => -0.05,
        crate::types::Sex::Other => 0.0,
    };
    let max_drop = (0.80 + (1.0 - endurance.min(1.8)) * 0.08).clamp(0.68, 0.90);
    let drop_fraction = (base_drop + sex_bias).clamp(0.25, max_drop);
    let old_arousal = state.arousal;
    let new_arousal = (old_arousal * (1.0 - drop_fraction)).clamp(0.0, 100.0);
    let drop_amount = old_arousal - new_arousal;
    state.arousal = new_arousal;

    // Длительность afterglow (в игровых минутах).
    let afterglow_min = (cfg.base_afterglow_min * raw_load / endurance).clamp(10.0, 360.0);
    // Множитель скорости роста во время afterglow (секс-машина быстрее разогревается снова).
    let growth_mult = (0.18 + (endurance - 0.6) * 0.25 / fatigue_factor.sqrt()).clamp(0.08, 0.85);

    state.afterglow_total_min = afterglow_min;
    state.afterglow_remaining_min = afterglow_min;
    state.afterglow_growth_mult = growth_mult;
    state.last_release_game_min = Some(now_game_min);
    state.last_updated_game_min = now_game_min;

    // Живое либидо чуть проседает при разрядке (сильнее при интенсивной сцене).
    if let Some(prof) = hero_profile {
        let dip = prof.libido_dip_per_release * (0.6 + int * 0.4);
        state.libido = (state.libido - dip).clamp(prof.min_libido, prof.max_libido);
    }

    ReleaseOutcome {
        drop_amount,
        afterglow_min,
        growth_mult,
        session_count: state.session_count,
    }
}
