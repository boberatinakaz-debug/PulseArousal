use crate::types::{ActorMeta, Stage, TickBreakdown};

#[derive(Clone, Debug)]
pub struct ActorState {
    pub meta: ActorMeta,
    pub arousal: f32,
    pub libido: f32,
    pub afterglow_remaining_min: f32,
    pub afterglow_total_min: f32,
    pub afterglow_growth_mult: f32,
    pub session_count: u32,
    pub last_release_game_min: Option<f64>,
    pub last_updated_game_min: f64,
    pub adrenaline_active: bool,
    pub adrenaline_tail_sec: f32,
    pub pinned: bool,
    pub start_reason: &'static str,
    pub last_change_real_sec: f64,
    pub peak_impatience_sec: f32,
    pub last_breakdown: TickBreakdown,
}

impl ActorState {
    pub fn new(meta: ActorMeta, arousal: f32, libido: f32, now_game_min: f64, reason: &'static str) -> Self {
        Self {
            meta,
            arousal: arousal.clamp(0.0, 100.0),
            libido: libido.clamp(0.0, 100.0),
            afterglow_remaining_min: 0.0,
            afterglow_total_min: 0.0,
            afterglow_growth_mult: 1.0,
            session_count: 0,
            last_release_game_min: None,
            last_updated_game_min: now_game_min,
            adrenaline_active: false,
            adrenaline_tail_sec: 0.0,
            pinned: false,
            start_reason: reason,
            last_change_real_sec: 0.0,
            peak_impatience_sec: 0.0,
            last_breakdown: TickBreakdown::default(),
        }
    }

    pub fn stage(&self) -> Stage {
        if !self.meta.is_eligible() {
            return Stage::Calm;
        }
        Stage::from_value(self.arousal)
    }

    pub fn in_afterglow(&self) -> bool {
        self.afterglow_remaining_min > 0.001 && self.arousal < 55.0
    }

    pub fn is_adrenaline_paused(&self) -> bool {
        self.adrenaline_active || self.adrenaline_tail_sec > 0.001
    }
}
