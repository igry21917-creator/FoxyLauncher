use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    sync::OnceLock,
    time::{Duration, Instant},
};
use tauri::State;
use tokio::sync::Mutex;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Atmosphere {
    live: bool,
    city: Option<City>,
    weather: Weather,
    phase: Phase,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Weather {
    #[default]
    Theme,
    Clear,
    Rain,
    Snow,
    Cloudy,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    #[default]
    Night,
    Dawn,
    Day,
    Dusk,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct City {
    name: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    admin1: String,
    latitude: f64,
    longitude: f64,
    timezone: String,
}

impl Atmosphere {
    fn allows(&self, lat: f64, lon: f64, timezone: &str) -> bool {
        self.live
            && self.city.as_ref().is_some_and(|city| {
                city.latitude == lat && city.longitude == lon && city.timezone == timezone
            })
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Current {
    temperature_2m: f64,
    weather_code: u8,
    is_day: u8,
}

#[derive(Deserialize)]
struct Forecast {
    current: Current,
}

struct Entry {
    coordinates: (f64, f64),
    fetched: Instant,
    current: Current,
}

#[derive(Default)]
pub struct Cache(Mutex<Vec<Entry>>);

async fn forecast(entries: &mut Vec<Entry>, lat: f64, lon: f64) -> crate::Result<Current> {
    entries.retain(|e| e.fetched.elapsed() < Duration::from_secs(1800));
    if let Some(entry) = entries.iter().find(|e| e.coordinates == (lat, lon)) {
        return Ok(entry.current.clone());
    }
    let url = reqwest::Url::parse(&format!(
            "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code,is_day&timezone=auto"
        )).map_err(|e| e.to_string())?;
    let current = get::<Forecast>(url)
        .await
        .map_err(|e| e.to_string())?
        .current;
    if entries.len() >= 16 {
        entries.remove(0);
    }
    entries.push(Entry {
        coordinates: (lat, lon),
        fetched: Instant::now(),
        current: current.clone(),
    });
    Ok(current)
}

async fn get<T: serde::de::DeserializeOwned>(url: reqwest::Url) -> anyhow::Result<T> {
    Ok(crate::game::download::client()?
        .get(url)
        .timeout(Duration::from_secs(12))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

fn local_search(query: &str) -> crate::Result<Vec<City>> {
    let query = query.trim().to_lowercase();
    if !(2..=100).contains(&query.chars().count()) {
        return Ok(Vec::new());
    }
    static CITIES: OnceLock<crate::Result<String>> = OnceLock::new();
    let rows = CITIES
        .get_or_init(|| {
            let mut data = String::new();
            flate2::read::GzDecoder::new(&include_bytes!("../data/cities.tsv.gz")[..])
                .read_to_string(&mut data)
                .map_err(|e| e.to_string())?;
            Ok(data)
        })
        .as_ref()
        .map_err(Clone::clone)?;
    // Rows are population ordered. Prefer exact names to prefix matches.
    let mut exact = Vec::new();
    let mut prefixes = Vec::new();
    for row in rows.lines() {
        let Some((aliases, fields)) = row.split_once('\t') else {
            continue;
        };
        let target = if aliases.split('|').any(|s| s == query) {
            &mut exact
        } else if prefixes.len() < 5 && aliases.split('|').any(|s| s.starts_with(&query)) {
            &mut prefixes
        } else {
            continue;
        };
        let mut parts = fields.split('\t');
        let (Some(name), Some(country), Some(lat), Some(lon), Some(timezone)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            continue;
        };
        target.push(City {
            name: name.into(),
            country: country.into(),
            admin1: String::new(),
            latitude: lat.parse().map_err(|_| "invalid latitude")?,
            longitude: lon.parse().map_err(|_| "invalid longitude")?,
            timezone: timezone.into(),
        });
        if exact.len() == 5 {
            break;
        }
    }
    Ok(exact.into_iter().chain(prefixes).take(5).collect())
}

#[tauri::command]
pub async fn search_city(query: String) -> crate::Result<Vec<City>> {
    tokio::task::spawn_blocking(move || local_search(&query))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn fetch_city_weather(
    lat: f64,
    lon: f64,
    timezone: String,
    cache: State<'_, Cache>,
    store: State<'_, crate::Store>,
) -> crate::Result<Current> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || timezone.is_empty() {
        return Err("invalid_city".into());
    }
    // Consent may have changed while waiting for another forecast.
    let mut entries = cache.0.lock().await;
    if !store
        .lock()?
        .profile
        .prefs
        .atmosphere
        .allows(lat, lon, &timezone)
    {
        return Err("weather_not_enabled_for_city".into());
    }
    forecast(&mut entries, lat, lon).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_requires_opt_in_and_selected_city() -> crate::Result<()> {
        let mut prefs = crate::Preferences::default().atmosphere;
        assert!(!prefs.live && prefs.city.is_none());
        let legacy: crate::Preferences = serde_json::from_str("{}").map_err(|e| e.to_string())?;
        assert!(!legacy.atmosphere.live);
        let city = local_search("Берлин")?
            .into_iter()
            .next()
            .ok_or("no city")?;
        assert_eq!(city.timezone, "Europe/Berlin");
        let (lat, lon) = (city.latitude, city.longitude);
        prefs.live = true;
        assert!(!prefs.allows(lat, lon, &city.timezone));
        prefs.city = Some(city.clone());
        assert!(prefs.allows(lat, lon, &city.timezone));
        assert!(!prefs.allows(0.0, lon, &city.timezone));
        prefs.live = false;
        assert!(!prefs.allows(lat, lon, &city.timezone));
        Ok(())
    }

    #[tokio::test]
    async fn reuses_current_and_evicts_expired() -> crate::Result<()> {
        let mut entries = Vec::new();
        for (age, code) in [(1801, 61), (1790, 71)] {
            entries.push(Entry {
                coordinates: (50.0, 30.0),
                fetched: Instant::now() - Duration::from_secs(age),
                current: Current {
                    temperature_2m: -2.5,
                    weather_code: code,
                    is_day: 0,
                },
            });
        }
        assert_eq!(forecast(&mut entries, 50.0, 30.0).await?.weather_code, 71);
        assert_eq!(entries.len(), 1);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires access to Open-Meteo"]
    async fn open_meteo_round_trip() -> crate::Result<()> {
        let cities = search_city("Берлин".into()).await?;
        let city = cities.first().ok_or("no city")?;
        let current = forecast(&mut Vec::new(), city.latitude, city.longitude).await?;
        assert!(!city.timezone.is_empty() && current.is_day <= 1);
        Ok(())
    }
}
