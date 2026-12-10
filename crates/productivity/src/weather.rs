//! Clima pelo Open-Meteo (grátis, sem chave, sem conta).

use crate::json::{self, Value};

pub const HOST: &str = "api.open-meteo.com";
pub const GEO_HOST: &str = "geocoding-api.open-meteo.com";

#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    /// Dias desde 1970.
    pub day: i64,
    pub code: u32,
    pub max: f32,
    pub min: f32,
    pub rain: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub temp: f32,
    pub code: u32,
    pub is_day: bool,
    pub days: Vec<Day>,
}

/// Caminho da previsão (atual + 5 dias) para a latitude e longitude.
pub fn forecast_path(lat: f64, lon: f64) -> String {
    format!(
        "/v1/forecast?latitude={lat:.3}&longitude={lon:.3}&current=temperature_2m,weather_code,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=5"
    )
}

/// Caminho da busca de cidade pelo nome.
pub fn geocode_path(name: &str) -> String {
    format!("/v1/search?name={}&count=1&language=pt&format=json", vitral_core::http::encode(name.trim()))
}

pub fn parse(body: &str) -> Option<Weather> {
    let v = json::parse(body)?;
    let cur = v.get("current")?;
    let temp = cur.get("temperature_2m")?.num()? as f32;
    let code = cur.get("weather_code").and_then(Value::num).unwrap_or(0.0) as u32;
    let is_day = cur.get("is_day").and_then(Value::num).unwrap_or(1.0) != 0.0;
    let mut days = Vec::new();
    if let Some(d) = v.get("daily") {
        let col = |k: &str| d.get(k).map(Value::arr).unwrap_or(&[]);
        let (time, codes, max, min, rain) =
            (col("time"), col("weather_code"), col("temperature_2m_max"), col("temperature_2m_min"), col("precipitation_probability_max"));
        for (i, t) in time.iter().enumerate() {
            let Some(day) = t.str().and_then(parse_date) else { continue };
            let (Some(mx), Some(mn)) = (max.get(i).and_then(Value::num), min.get(i).and_then(Value::num)) else { continue };
            days.push(Day {
                day,
                code: codes.get(i).and_then(Value::num).unwrap_or(0.0) as u32,
                max: mx as f32,
                min: mn as f32,
                rain: rain.get(i).and_then(Value::num).map(|r| r as u32),
            });
        }
    }
    Some(Weather { temp, code, is_day, days })
}

/// (latitude, longitude, "Cidade, Estado").
pub fn parse_geocode(body: &str) -> Option<(f64, f64, String)> {
    let v = json::parse(body)?;
    let r = v.get("results")?.arr().first()?;
    let lat = r.get("latitude")?.num()?;
    let lon = r.get("longitude")?.num()?;
    let mut name = r.get("name").and_then(Value::str).unwrap_or("").to_string();
    if let Some(a) = r.get("admin1").and_then(Value::str) {
        name = format!("{name}, {a}");
    }
    Some((lat, lon, name))
}

fn parse_date(s: &str) -> Option<i64> {
    let mut it = s.split('-');
    let y = it.next()?.parse().ok()?;
    let m = it.next()?.parse().ok()?;
    let d = it.next()?.parse().ok()?;
    Some(crate::time::days_from_civil(y, m, d))
}

/// Descrição do código de tempo da OMM (WMO), em português.
pub fn describe(code: u32) -> &'static str {
    match code {
        0 => "Céu limpo",
        1 => "Quase limpo",
        2 => "Parcialmente nublado",
        3 => "Nublado",
        45 | 48 => "Neblina",
        51 | 53 | 55 | 56 | 57 => "Garoa",
        61 | 63 | 66 => "Chuva",
        65 | 67 => "Chuva forte",
        71 | 73 | 75 | 77 => "Neve",
        80 | 81 => "Pancadas de chuva",
        82 => "Pancadas fortes",
        85 | 86 => "Neve",
        95 => "Trovoadas",
        96 | 99 => "Trovoadas com granizo",
        _ => "—",
    }
}

/// Que desenho usar para o código.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

pub fn sky(code: u32) -> Sky {
    match code {
        0 | 1 => Sky::Clear,
        2 => Sky::PartlyCloudy,
        3 => Sky::Cloudy,
        45 | 48 => Sky::Fog,
        51..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95..=99 => Sky::Storm,
        _ => Sky::Cloudy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_forecast() {
        let body = r#"{"latitude":-23.5,"current_units":{"temperature_2m":"°C"},"current":{"time":"2026-12-10T13:45","interval":900,"temperature_2m":27.4,"weather_code":2,"is_day":1},
        "daily_units":{"time":"iso8601"},"daily":{"time":["2026-12-10","2026-12-11"],"weather_code":[3,61],"temperature_2m_max":[29.1,25.0],"temperature_2m_min":[19.2,18.0],"precipitation_probability_max":[10,null]}}"#;
        let w = parse(body).unwrap();
        assert_eq!(w.temp, 27.4);
        assert_eq!(w.code, 2);
        assert!(w.is_day);
        assert_eq!(w.days.len(), 2);
        assert_eq!(w.days[1].rain, None);
        assert_eq!(w.days[0].day, crate::time::days_from_civil(2026, 12, 10));
        assert_eq!(sky(61), Sky::Rain);
    }

    #[test]
    fn parses_geocode() {
        let body = r#"{"results":[{"id":1,"name":"Curitiba","latitude":-25.42,"longitude":-49.27,"admin1":"Paraná"}],"generationtime_ms":0.5}"#;
        assert_eq!(parse_geocode(body), Some((-25.42, -49.27, "Curitiba, Paraná".into())));
        assert_eq!(parse_geocode(r#"{"generationtime_ms":0.5}"#), None);
    }
}
