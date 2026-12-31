use pulse_core::{ArousalEngine, HeroId};

pub fn resolve_state_path(ini_path: &str) -> String {
    if let Some(pos) = ini_path.rfind(['\\', '/']) {
        format!("{}\\PulseArousal_state.ini", &ini_path[..pos])
    } else {
        "mods\\PulseArousal_state.ini".to_string()
    }
}

fn legacy_state_path(path: &str) -> Option<String> {
    path.rfind(['\\', '/'])
        .map(|pos| format!("{}\\ViceArousal_state.ini", &path[..pos]))
}

pub fn save_state(path: &str, engine: &ArousalEngine, active_hero: HeroId, now_game_min: f64) {
    let mut out = String::with_capacity(512);
    out.push_str("[Meta]\nversion=1\n");
    out.push_str(&format!(
        "active_hero={}\n",
        match active_hero {
            HeroId::Lucia => "Lucia",
            HeroId::Jason => "Jason",
        }
    ));
    out.push_str(&format!("saved_game_min={:.3}\n\n", now_game_min));

    for (sec, h) in [("Lucia", HeroId::Lucia), ("Jason", HeroId::Jason)] {
        let st = engine.store.hero(h);
        out.push_str(&format!("[{sec}]\n"));
        out.push_str(&format!("arousal={:.3}\n", st.arousal));
        out.push_str(&format!("libido={:.3}\n", st.libido));
        out.push_str(&format!("afterglow_remaining_min={:.3}\n", st.afterglow_remaining_min));
        out.push_str(&format!("afterglow_total_min={:.3}\n", st.afterglow_total_min));
        out.push_str(&format!("afterglow_growth_mult={:.4}\n", st.afterglow_growth_mult));
        out.push_str(&format!("session_count={}\n", st.session_count));
        out.push_str(&format!("peak_impatience_sec={:.1}\n", st.peak_impatience_sec));
        match st.last_release_game_min {
            Some(v) => out.push_str(&format!("last_release_game_min={v:.3}\n")),
            None => out.push_str("last_release_game_min=none\n"),
        }
        out.push_str(&format!("last_updated_game_min={:.3}\n\n", st.last_updated_game_min));
    }

    let _ = std::fs::write(path, out);
}

pub fn load_state(path: &str, engine: &mut ArousalEngine, now_game_min: f64, real_sec: f64) -> Option<HeroId> {
    let text = std::fs::read_to_string(path)
        .or_else(|_| {
            legacy_state_path(path)
                .map(std::fs::read_to_string)
                .unwrap_or_else(|| Err(std::io::Error::from(std::io::ErrorKind::NotFound)))
        })
        .ok()?;
    let mut cur_sec = String::new();
    let mut active_hero = None;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            cur_sec = s.trim().to_string();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if cur_sec.eq_ignore_ascii_case("Meta") && key.eq_ignore_ascii_case("active_hero") {
            active_hero = match val {
                "Lucia" => Some(HeroId::Lucia),
                "Jason" => Some(HeroId::Jason),
                _ => None,
            };
            continue;
        }
        let target_hero = if cur_sec.eq_ignore_ascii_case("Lucia") {
            Some(HeroId::Lucia)
        } else if cur_sec.eq_ignore_ascii_case("Jason") {
            Some(HeroId::Jason)
        } else {
            None
        };
        if let Some(h) = target_hero {
            let st = engine.store.hero_mut(h);
            match key {
                "arousal" => {
                    if let Ok(x) = val.parse::<f32>() {
                        st.arousal = x.clamp(0.0, 100.0);
                    }
                }
                "libido" => {
                    if let Ok(x) = val.parse::<f32>() {
                        let prof = engine.config.hero(h);
                        st.libido = x.clamp(prof.min_libido, prof.max_libido);
                    }
                }
                "afterglow_remaining_min" => {
                    if let Ok(x) = val.parse::<f32>() {
                        st.afterglow_remaining_min = x.clamp(0.0, 360.0);
                    }
                }
                "afterglow_total_min" => {
                    if let Ok(x) = val.parse::<f32>() {
                        st.afterglow_total_min = x.clamp(0.0, 360.0);
                    }
                }
                "afterglow_growth_mult" => {
                    if let Ok(x) = val.parse::<f32>() {
                        st.afterglow_growth_mult = x.clamp(0.05, 1.5);
                    }
                }
                "session_count" => {
                    if let Ok(x) = val.parse::<u32>() {
                        st.session_count = x;
                    }
                }
                "peak_impatience_sec" => {
                    if let Ok(x) = val.parse::<f32>() {
                        st.peak_impatience_sec = x.clamp(0.0, 3600.0);
                    }
                }
                "last_release_game_min" => {
                    st.last_release_game_min = if val.eq_ignore_ascii_case("none") {
                        None
                    } else {
                        val.parse::<f64>().ok()
                    };
                }
                "last_updated_game_min" => {
                    if let Ok(x) = val.parse::<f64>() {
                        st.last_updated_game_min = x;
                    }
                }
                _ => {}
            }
        }
    }

    for h in [HeroId::Lucia, HeroId::Jason] {
        let dt = now_game_min - engine.store.hero(h).last_updated_game_min;
        if dt > 0.0 && dt <= 43200.0 {
            engine.catch_up_hero(h, now_game_min, real_sec);
        } else {
            let st = engine.store.hero_mut(h);
            st.last_updated_game_min = now_game_min;
            if let Some(rel) = st.last_release_game_min {
                if rel > now_game_min {
                    st.last_release_game_min = Some(now_game_min);
                }
            }
        }
    }

    active_hero
}