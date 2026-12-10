//! The weather, as a short French text for the AI to say: OpenWeather when
//! a key is set, otherwise Open-Meteo (free, no key).

use crate::config::Config;
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::time::Duration;

fn get(url: &str) -> Result<Value> {
    Ok(ureq::get(url)
        .timeout(Duration::from_secs(8))
        .call()?
        .into_json()?)
}

/// `day`: 0 today, 1 tomorrow.
pub fn report(cfg: &Config, city: &str, day: u32) -> Result<String> {
    let city = city.trim();
    if city.is_empty() {
        return Err(anyhow!(
            "ville inconnue : demande-la à l'utilisateur (il peut dire « retiens que j'habite à … »)"
        ));
    }
    if !cfg.openweather_key.trim().is_empty() {
        match openweather(cfg.openweather_key.trim(), city, day) {
            Ok(r) => return Ok(r),
            Err(e) => crate::log::line(&format!("openweather : {e} — Open-Meteo")),
        }
    }
    open_meteo(city, day)
}

fn openweather(key: &str, city: &str, day: u32) -> Result<String> {
    let q = crate::url_encode(city);
    let base = "https://api.openweathermap.org/data/2.5";
    let now = get(&format!(
        "{base}/weather?q={q}&appid={key}&units=metric&lang=fr"
    ))?;
    let fc = get(&format!(
        "{base}/forecast?q={q}&appid={key}&units=metric&lang=fr"
    ))?;
    let today = chrono::Local::now().date_naive() + chrono::Days::new(day as u64);
    let (mut lo, mut hi, mut rain, mut desc) = (f64::MAX, f64::MIN, 0f64, Vec::<String>::new());
    for it in fc["list"].as_array().into_iter().flatten() {
        let t = it["dt"].as_i64().unwrap_or(0);
        let d = chrono::DateTime::from_timestamp(t, 0)
            .map(|d| d.with_timezone(&chrono::Local).date_naive());
        if d != Some(today) {
            continue;
        }
        let temp = it["main"]["temp"].as_f64().unwrap_or(0.0);
        lo = lo.min(temp);
        hi = hi.max(temp);
        rain = rain.max(it["pop"].as_f64().unwrap_or(0.0));
        if let Some(w) = it["weather"][0]["description"].as_str() {
            if !desc.iter().any(|x| x == w) {
                desc.push(w.into());
            }
        }
    }
    let name = now["name"].as_str().unwrap_or(city);
    let mut s = format!(
        "Météo à {name} ({}) :",
        if day == 0 { "aujourd'hui" } else { "demain" }
    );
    if day == 0 {
        s += &format!(
            " maintenant {:.0} °C, {}, vent {:.0} km/h.",
            now["main"]["temp"].as_f64().unwrap_or(0.0),
            now["weather"][0]["description"].as_str().unwrap_or(""),
            now["wind"]["speed"].as_f64().unwrap_or(0.0) * 3.6
        );
    }
    if hi > f64::MIN {
        s += &format!(
            " Entre {lo:.0} et {hi:.0} °C, {}, risque de pluie {:.0} %.",
            desc.join(" puis "),
            rain * 100.0
        );
    }
    Ok(s)
}

/// WMO weather codes, in French.
fn code(c: i64) -> &'static str {
    match c {
        0 => "ciel dégagé",
        1 => "plutôt dégagé",
        2 => "partiellement nuageux",
        3 => "couvert",
        45 | 48 => "brouillard",
        51..=57 => "bruine",
        61 | 63 | 80 | 81 => "pluie",
        65 | 82 => "forte pluie",
        66 | 67 => "pluie verglaçante",
        71..=77 | 85 | 86 => "neige",
        95..=99 => "orages",
        _ => "temps variable",
    }
}

fn open_meteo(city: &str, day: u32) -> Result<String> {
    let g = get(&format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=fr",
        crate::url_encode(city)
    ))?;
    let place = &g["results"][0];
    let (lat, lon) = (
        place["latitude"]
            .as_f64()
            .ok_or_else(|| anyhow!("ville « {city} » introuvable"))?,
        place["longitude"].as_f64().unwrap_or(0.0),
    );
    let w = get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}\
         &current=temperature_2m,weather_code,wind_speed_10m\
         &daily=temperature_2m_max,temperature_2m_min,precipitation_probability_max,weather_code\
         &timezone=auto&forecast_days=2"
    ))?;
    let d = day as usize;
    let daily = &w["daily"];
    let name = place["name"].as_str().unwrap_or(city);
    let mut s = format!(
        "Météo à {name} ({}) :",
        if day == 0 { "aujourd'hui" } else { "demain" }
    );
    if day == 0 {
        let c = &w["current"];
        s += &format!(
            " maintenant {:.0} °C, {}, vent {:.0} km/h.",
            c["temperature_2m"].as_f64().unwrap_or(0.0),
            code(c["weather_code"].as_i64().unwrap_or(-1)),
            c["wind_speed_10m"].as_f64().unwrap_or(0.0)
        );
    }
    s += &format!(
        " Entre {:.0} et {:.0} °C, {}, risque de pluie {:.0} %.",
        daily["temperature_2m_min"][d].as_f64().unwrap_or(0.0),
        daily["temperature_2m_max"][d].as_f64().unwrap_or(0.0),
        code(daily["weather_code"][d].as_i64().unwrap_or(-1)),
        daily["precipitation_probability_max"][d]
            .as_f64()
            .unwrap_or(0.0)
    );
    Ok(s)
}
