use std::collections::{HashMap, VecDeque};
use crate::config::Config;
use crate::model::ActorState;
use crate::types::{ActorKey, ActorMeta, HeroId, Sex};

/// Двухуровневое хранилище:
/// 1) Постоянные профили (Lucia, Jason + pinned NPC)
/// 2) LRU-кеш массовки в RAM
pub struct Store {
    pub lucia: ActorState,
    pub jason: ActorState,
    pub pinned: HashMap<u64, ActorState>,
    crowd: HashMap<u64, ActorState>,
    crowd_lru: VecDeque<u64>,
    crowd_cap: usize,
}

impl Store {
    pub fn new(cfg: &Config, now_game_min: f64) -> Self {
        Self {
            lucia: ActorState::new(
                ActorMeta::adult_human(Sex::Female),
                12.0,
                cfg.lucia.initial_libido,
                now_game_min,
                "hero_init",
            ),
            jason: ActorState::new(
                ActorMeta::adult_human(Sex::Male),
                15.0,
                cfg.jason.initial_libido,
                now_game_min,
                "hero_init",
            ),
            pinned: HashMap::new(),
            crowd: HashMap::new(),
            crowd_lru: VecDeque::new(),
            crowd_cap: cfg.crowd_cache_cap.max(8),
        }
    }

    pub fn hero(&self, id: HeroId) -> &ActorState {
        match id {
            HeroId::Lucia => &self.lucia,
            HeroId::Jason => &self.jason,
        }
    }

    pub fn hero_mut(&mut self, id: HeroId) -> &mut ActorState {
        match id {
            HeroId::Lucia => &mut self.lucia,
            HeroId::Jason => &mut self.jason,
        }
    }

    pub fn get(&self, key: ActorKey) -> Option<&ActorState> {
        match key {
            ActorKey::Hero(h) => Some(self.hero(h)),
            ActorKey::Npc(id) => self.pinned.get(&id).or_else(|| self.crowd.get(&id)),
        }
    }

    pub fn get_mut(&mut self, key: ActorKey) -> Option<&mut ActorState> {
        match key {
            ActorKey::Hero(h) => Some(self.hero_mut(h)),
            ActorKey::Npc(id) => {
                if self.pinned.contains_key(&id) {
                    self.pinned.get_mut(&id)
                } else {
                    self.touch_lru(id);
                    self.crowd.get_mut(&id)
                }
            }
        }
    }

    pub fn insert_crowd(&mut self, id: u64, state: ActorState) {
        if self.pinned.contains_key(&id) {
            self.pinned.insert(id, state);
            return;
        }
        self.crowd.insert(id, state);
        self.touch_lru(id);
        while self.crowd.len() > self.crowd_cap {
            if let Some(evict) = self.crowd_lru.pop_front() {
                self.crowd.remove(&evict);
            } else {
                break;
            }
        }
    }

    pub fn pin(&mut self, id: u64) -> bool {
        if let Some(mut st) = self.crowd.remove(&id) {
            st.pinned = true;
            self.crowd_lru.retain(|x| *x != id);
            self.pinned.insert(id, st);
            true
        } else if let Some(st) = self.pinned.get_mut(&id) {
            st.pinned = true;
            true
        } else {
            false
        }
    }

    pub fn unpin(&mut self, id: u64) -> bool {
        if let Some(mut st) = self.pinned.remove(&id) {
            st.pinned = false;
            self.insert_crowd(id, st);
            true
        } else {
            false
        }
    }

    pub fn crowd_len(&self) -> usize {
        self.crowd.len()
    }

    pub fn pinned_len(&self) -> usize {
        self.pinned.len()
    }

    pub fn clear_crowd(&mut self) {
        self.crowd.clear();
        self.crowd_lru.clear();
    }

    fn touch_lru(&mut self, id: u64) {
        self.crowd_lru.retain(|x| *x != id);
        self.crowd_lru.push_back(id);
    }
}
