#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Language {
    #[default]
    Ru,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeroId {
    Lucia,
    Jason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sex {
    Female,
    Male,
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AgeGroup {
    Young,
    Middle,
    Older,
    #[default]
    Unknown,
}

impl AgeGroup {
    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Young, Language::Ru) => "Молодой",
            (Self::Young, Language::En) => "Young",
            (Self::Middle, Language::Ru) => "Средний",
            (Self::Middle, Language::En) => "Middle",
            (Self::Older, Language::Ru) => "Пожилой",
            (Self::Older, Language::En) => "Elderly",
            (Self::Unknown, _) => "?",
        }
    }

    pub fn start_mult(self) -> f32 {
        match self {
            Self::Young => 1.15,
            Self::Middle => 0.90,
            Self::Older => 0.60,
            Self::Unknown => 1.00,
        }
    }

    pub fn base_libido(self) -> f32 {
        match self {
            Self::Young => 60.0,
            Self::Middle => 48.0,
            Self::Older => 32.0,
            Self::Unknown => 50.0,
        }
    }

    pub fn peak_mult(self) -> f32 {
        match self {
            Self::Young => 1.30,
            Self::Middle => 0.90,
            Self::Older => 0.40,
            Self::Unknown => 1.00,
        }
    }

    pub fn endurance(self) -> f32 {
        match self {
            Self::Young => 1.15,
            Self::Middle => 0.95,
            Self::Older => 0.70,
            Self::Unknown => 1.00,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActorKey {
    Hero(HeroId),
    Npc(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorMeta {
    pub sex: Sex,
    pub age: AgeGroup,
    pub is_child: bool,
    pub is_animal: bool,
    pub is_dead: bool,
}

impl ActorMeta {
    pub fn adult_human(sex: Sex) -> Self {
        Self::adult_human_age(sex, AgeGroup::Unknown)
    }

    pub fn adult_human_age(sex: Sex, age: AgeGroup) -> Self {
        Self {
            sex,
            age,
            is_child: false,
            is_animal: false,
            is_dead: false,
        }
    }

    pub fn is_eligible(self) -> bool {
        !self.is_child && !self.is_animal && !self.is_dead
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Calm,
    Warm,
    Aroused,
    Hot,
    Peak,
}

impl Stage {
    pub fn from_value(v: f32) -> Self {
        if v >= 90.0 {
            Self::Peak
        } else if v >= 70.0 {
            Self::Hot
        } else if v >= 45.0 {
            Self::Aroused
        } else if v >= 20.0 {
            Self::Warm
        } else {
            Self::Calm
        }
    }

    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Calm, Language::Ru) => "Спокоен",
            (Self::Calm, Language::En) => "Calm",
            (Self::Warm, Language::Ru) => "Интерес",
            (Self::Warm, Language::En) => "Warm",
            (Self::Aroused, Language::Ru) => "Возбуждён",
            (Self::Aroused, Language::En) => "Aroused",
            (Self::Hot, Language::Ru) => "Горячий",
            (Self::Hot, Language::En) => "Hot",
            (Self::Peak, Language::Ru) => "На пределе",
            (Self::Peak, Language::En) => "Peak",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZoneKind {
    Beach,
    Club,
    Street,
    Downtown,
    Private,
}

impl ZoneKind {
    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Beach, Language::Ru) => "Пляж / бассейн",
            (Self::Beach, Language::En) => "Beach / Pool",
            (Self::Club, Language::Ru) => "Клуб / бар",
            (Self::Club, Language::En) => "Club / Bar",
            (Self::Street, Language::Ru) => "Улица",
            (Self::Street, Language::En) => "Street",
            (Self::Downtown, Language::Ru) => "Деловой центр",
            (Self::Downtown, Language::En) => "Downtown",
            (Self::Private, Language::Ru) => "Приват",
            (Self::Private, Language::En) => "Private",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleMode {
    SlowGrow,
    Freeze,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Always,
    Off,
    Dynamic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImpulseSource {
    Time,
    Env,
    ExposureNearbyMale,
    ExposureNearbyFemale,
    AdrenalinePause,
    Afterglow,
    Intoxication,
    External,
}

impl ImpulseSource {
    pub fn label_ru(self) -> &'static str {
        self.label(Language::Ru)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Self::Time, Language::Ru) => "Время (либидо)",
            (Self::Time, Language::En) => "Time (libido)",
            (Self::Env, Language::Ru) => "Локация / час",
            (Self::Env, Language::En) => "Location / hr",
            (Self::ExposureNearbyMale, Language::Ru) => "Одежда рядом (М)",
            (Self::ExposureNearbyMale, Language::En) => "Outfits nearby (M)",
            (Self::ExposureNearbyFemale, Language::Ru) => "Одежда рядом (Ж)",
            (Self::ExposureNearbyFemale, Language::En) => "Outfits nearby (F)",
            (Self::AdrenalinePause, Language::Ru) => "Адреналин (пауза)",
            (Self::AdrenalinePause, Language::En) => "Adrenaline (pause)",
            (Self::Afterglow, _) => "Afterglow",
            (Self::Intoxication, Language::Ru) => "Алкоголь / опьянение",
            (Self::Intoxication, Language::En) => "Intoxication",
            (Self::External, Language::Ru) => "Внешний мод",
            (Self::External, Language::En) => "External mod",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceDelta {
    pub source: ImpulseSource,
    pub delta: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TickBreakdown {
    pub total_delta: f32,
    pub paused_by_adrenaline: bool,
    pub in_afterglow: bool,
    pub items: Vec<SourceDelta>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ArousalEvent {
    StageChanged {
        actor: ActorKey,
        old: Stage,
        new: Stage,
    },
    PeakReached {
        actor: ActorKey,
    },
    Released {
        actor: ActorKey,
        intensity: f32,
        drop_amount: f32,
        afterglow_min: f32,
        session_count: u32,
    },
    AdrenalineStateChanged {
        actor: ActorKey,
        paused: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClothingSlots {
    pub top_exposure: f32,
    pub bottom_exposure: f32,
    pub is_swimwear_or_underwear: bool,
    pub override_tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NpcObservation {
    pub key: ActorKey,
    pub meta: ActorMeta,
    pub slots: ClothingSlots,
    pub proximity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorldContext {
    pub zone: ZoneKind,
    pub hour: f32,
    pub game_minutes: f64,
    pub real_seconds: f64,
}
