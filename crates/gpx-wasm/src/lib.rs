//! Browser bindings for gpx-core. All conversion happens locally in the
//! visitor's browser; no file data ever leaves the device.

use wasm_bindgen::prelude::*;

/// Convert GPX bytes to "kml" | "kmz" | "xlsx". Returns the file bytes.
#[wasm_bindgen]
pub fn convert(input: &[u8], format: &str, base_name: &str) -> Result<Vec<u8>, JsValue> {
    gpx_core::convert(input, format, base_name).map_err(|e| JsValue::from_str(&e))
}

/// Parse GPX bytes and return a JSON summary string.
#[wasm_bindgen]
pub fn summarize(input: &[u8]) -> Result<String, JsValue> {
    let data = gpx_core::parse_gpx(input).map_err(|e| JsValue::from_str(&e))?;
    let s = data.summary();
    let ele = |v: Option<f64>| match v {
        Some(x) => format!("{x:.1}"),
        None => "null".to_string(),
    };
    Ok(format!(
        "{{\"waypoints\":{},\"routes\":{},\"routePoints\":{},\"tracks\":{},\"trackPoints\":{},\"distanceKm\":{:.3},\"eleMin\":{},\"eleMax\":{}}}",
        s.waypoints,
        s.routes,
        s.route_points,
        s.tracks,
        s.track_points,
        s.track_distance_km,
        ele(s.ele_min),
        ele(s.ele_max),
    ))
}
