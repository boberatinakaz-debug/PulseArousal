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
        match self {
            Self::Young => "Молодой",
            Self::Middle => "Средний",
            Self::Older => "Пожилой",
            Self::Unknown => "?",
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
        match self {
            Self::Calm => "Спокоен",
            Self::Warm => "Интерес",
            Self::Aroused => "Возбуждён",
            Self::Hot => "Горячий",
            Self::Peak => "На пределе",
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
        match self {
            Self::Beach => "Пляж / бассейн",
            Self::Club => "Клуб / бар",
            Self::Street => "Улица",
            Self::Downtown => "Деловой центр",
            Self::Private => "Приват",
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
        match self {
            Self::Time => "Время (либидо)",
            Self::Env => "Локация / час",
            Self::ExposureNearbyMale => "Одежда рядом (М)",
            Self::ExposureNearbyFemale => "Одежда рядом (Ж)",
            Self::AdrenalinePause => "Адреналин (пауза)",
            Self::Afterglow => "Afterglow",
            Self::Intoxication => "Алкоголь / опьянение",
            Self::External => "Внешний мод",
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
