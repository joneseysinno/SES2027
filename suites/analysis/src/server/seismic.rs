//! Geocode an address and pull the adopted edition's values from USGS.
//!
//! ASCE 7-22: the service answers SDS and SD1 for the site class, frozen as
//! they came. ASCE 7-16: only the mapped SS, S1 and TL are kept (they do not
//! depend on the soil) and the sheet works the rest with Fa and Fv, since the
//! service leaves SD1 blank where 11.4.8 applies.

use serde::Deserialize;
use ses_criteria::seismic_motion::TypedMotion;
use ses_criteria::{RiskCategory, SeismicSnapshot, SiteClass};
use ses_ports::{SesError, SesResult};

use crate::dto::SeismicLookupRequest;
use crate::dto::SeismicLookupResponse;

const CENSUS_URL: &str = "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress";
const USGS_URL: &str = "https://earthquake.usgs.gov/ws/building-codes";

/// HTTP GET that returns response body text. Tests inject a stub.
pub trait HttpGet: Send + Sync {
    fn get(&self, url: &str) -> SesResult<String>;

    /// The body as bytes (an image). Text services need not override it.
    fn get_bytes(&self, url: &str) -> SesResult<Vec<u8>> {
        self.get(url).map(String::into_bytes)
    }
}

pub struct ReqwestGet;

impl HttpGet for ReqwestGet {
    fn get(&self, url: &str) -> SesResult<String> {
        let response = reqwest::blocking::Client::new()
            .get(url)
            .send()
            .map_err(|e| SesError::Internal(format!("Lookup failed: {e}")))?;
        if !response.status().is_success() {
            return Err(SesError::Internal(format!(
                "Lookup returned HTTP {}",
                response.status()
            )));
        }
        response
            .text()
            .map_err(|e| SesError::Internal(format!("Lookup body unreadable: {e}")))
    }

    fn get_bytes(&self, url: &str) -> SesResult<Vec<u8>> {
        // Terrain images take 5 to 20 s to render on the USGS side.
        let response = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .build()
            .map_err(|e| SesError::Internal(format!("Lookup failed: {e}")))?
            .get(url)
            .send()
            .map_err(|e| SesError::Internal(format!("Lookup failed: {e}")))?;
        if !response.status().is_success() {
            return Err(SesError::Internal(format!("Lookup returned HTTP {}", response.status())));
        }
        response
            .bytes()
            .map(|b| b.to_vec())
            .map_err(|e| SesError::Internal(format!("Lookup body unreadable: {e}")))
    }
}

#[derive(Debug, Deserialize)]
struct CensusRoot {
    result: CensusResult,
}

#[derive(Debug, Deserialize)]
struct CensusResult {
    #[serde(rename = "addressMatches")]
    address_matches: Vec<CensusMatch>,
}

#[derive(Debug, Deserialize)]
struct CensusMatch {
    #[serde(rename = "matchedAddress")]
    matched_address: String,
    coordinates: CensusCoords,
}

#[derive(Debug, Deserialize)]
struct CensusCoords {
    x: f64,
    y: f64,
}

#[derive(Debug, Deserialize)]
struct UsgsRoot {
    request: UsgsRequest,
    response: Option<UsgsResponse>,
}

#[derive(Debug, Deserialize)]
struct UsgsRequest {
    status: String,
    date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UsgsResponse {
    data: serde_json::Value,
}

/// The values of a 7-16 answer that do not depend on the soil.
#[derive(Debug, Deserialize)]
struct MappedData {
    ss: f64,
    s1: f64,
    #[serde(default)]
    tl: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct UsgsData {
    ss: f64,
    s1: f64,
    sds: f64,
    sd1: f64,
    sms: f64,
    sm1: f64,
    sdc: String,
    pgam: f64,
    tl: f64,
    ts: f64,
    t0: f64,
}

pub fn lookup(http: &dyn HttpGet, req: &SeismicLookupRequest) -> SesResult<SeismicLookupResponse> {
    let risk = RiskCategory::from_id(&req.risk_category);
    let site = SiteClass::from_id(&req.site_class);
    let Some(site_param) = site.usgs_param() else {
        return Err(SesError::Invalid(
            "Site Class F needs a geotechnical site response analysis.".into(),
        ));
    };

    let (latitude, longitude, matched_address) = if let (Some(lat), Some(lon)) =
        (req.latitude, req.longitude)
    {
        (
            lat,
            lon,
            req.matched_address
                .clone()
                .unwrap_or_else(|| req.address.clone()),
        )
    } else {
        geocode(http, &req.address)?
    };

    let older = req.edition == "asce-7-16";
    let edition = if older { "asce7-16" } else { "asce7-22" };
    // SS and S1 are the same for every class; C is one 7-16 always accepts.
    let site_param = if older { "C" } else { site_param };
    let url = format!(
        "{USGS_URL}/{edition}/calculate?latitude={latitude}&longitude={longitude}&siteClass={site_param}&riskCategory={}&title={}",
        risk.id(),
        urlencoding_lite(&req.address)
    );
    let body = http.get(&url)?;
    let parsed: UsgsRoot = serde_json::from_str(&body)
        .map_err(|e| SesError::Internal(format!("USGS response could not be read: {e}")))?;
    if parsed.request.status != "success" {
        return Err(SesError::Internal(
            "USGS did not return design values for that location.".into(),
        ));
    }
    let data = parsed
        .response
        .ok_or_else(|| SesError::Internal("USGS response had no data.".into()))?
        .data;
    let unread = |e: serde_json::Error| SesError::Internal(format!("USGS response could not be read: {e}"));
    let date = parsed.request.date.unwrap_or_default();
    let seismic = if older {
        let d: MappedData = serde_json::from_value(data).map_err(unread)?;
        SeismicSnapshot {
            request_url: url,
            response_date: date,
            ..SeismicSnapshot::typed(TypedMotion { ss: Some(d.ss), s1: Some(d.s1), tl: d.tl, ..Default::default() })
        }
    } else {
        let data: UsgsData = serde_json::from_value(data).map_err(unread)?;
        SeismicSnapshot {
            ss: data.ss,
            s1: data.s1,
            sds: data.sds,
            sd1: data.sd1,
            sms: data.sms,
            sm1: data.sm1,
            sdc: data.sdc,
            pgam: data.pgam,
            tl: data.tl,
            ts: data.ts,
            t0: data.t0,
            request_url: url,
            response_date: date,
            typed: None,
        }
    };

    Ok(SeismicLookupResponse {
        address: req.address.clone(),
        matched_address,
        latitude,
        longitude,
        risk_category: risk.id().to_string(),
        site_class: site.id().to_string(),
        seismic,
    })
}

pub(crate) fn geocode(http: &dyn HttpGet, address: &str) -> SesResult<(f64, f64, String)> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err(SesError::Invalid(
            "Enter an address, or latitude and longitude.".into(),
        ));
    }
    let url = format!(
        "{CENSUS_URL}?address={}&benchmark=Public_AR_Current&format=json",
        urlencoding_lite(trimmed)
    );
    let body = http.get(&url)?;
    let parsed: CensusRoot = serde_json::from_str(&body)
        .map_err(|e| SesError::Internal(format!("Geocoder response could not be read: {e}")))?;
    let m = parsed.result.address_matches.into_iter().next().ok_or_else(|| {
        SesError::Invalid(
            "The address could not be found. Enter latitude and longitude.".into(),
        )
    })?;
    Ok((m.coordinates.y, m.coordinates.x, m.matched_address))
}

fn urlencoding_lite(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct Stub {
        map: Mutex<HashMap<String, String>>,
    }

    impl HttpGet for Stub {
        fn get(&self, url: &str) -> SesResult<String> {
            let map = self.map.lock().unwrap();
            map.iter()
                .find(|(k, _)| url.contains(k.as_str()) || k.as_str() == url)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| SesError::Internal(format!("no stub for {url}")))
        }
    }

    #[test]
    fn lookup_from_fixture_json() {
        let census = r#"{
            "result": {
                "addressMatches": [{
                    "matchedAddress": "123 Main St, Logan, UT",
                    "coordinates": { "x": -111.8, "y": 41.7 }
                }]
            }
        }"#;
        let usgs = r#"{
            "request": { "status": "success", "date": "2026-01-01T00:00:00Z" },
            "response": {
                "data": {
                    "ss": 0.9, "s1": 0.3, "sds": 0.6, "sd1": 0.2,
                    "sms": 0.9, "sm1": 0.3, "sdc": "D", "pgam": 0.4,
                    "tl": 8.0, "ts": 0.33, "t0": 0.066
                }
            }
        }"#;
        let stub = Stub {
            map: Mutex::new(HashMap::from([
                ("geocoding.geo.census.gov".into(), census.into()),
                ("earthquake.usgs.gov".into(), usgs.into()),
            ])),
        };
        let out = lookup(
            &stub,
            &SeismicLookupRequest {
                address: "123 Main St, Logan, UT".into(),
                risk_category: "II".into(),
                site_class: "Default".into(),
                latitude: None,
                longitude: None,
                matched_address: None,
                edition: "asce-7-22".into(),
            },
        )
        .unwrap();
        assert!((out.latitude - 41.7).abs() < 1e-9);
        assert_eq!(out.seismic.sdc, "D");
        assert!((out.seismic.sds - 0.6).abs() < 1e-9);
    }

    #[test]
    fn a_7_16_project_asks_for_7_16_and_keeps_the_mapped_values() {
        // Where 11.4.8 applies the service answers no SD1 and no SDC.
        let usgs = r#"{
            "request": { "status": "success", "date": "2026-01-01T00:00:00Z" },
            "response": { "data": { "ss": 0.8, "s1": 0.26, "sds": 0.64, "sd1": null, "sdc": null, "tl": 8 } }
        }"#;
        let stub = Stub { map: Mutex::new(HashMap::from([("/asce7-16/calculate".into(), usgs.into())])) };
        let req = SeismicLookupRequest {
            address: String::new(),
            risk_category: "II".into(),
            site_class: "Default".into(),
            latitude: Some(39.0),
            longitude: Some(-111.0),
            matched_address: None,
            edition: "asce-7-16".into(),
        };
        let seismic = lookup(&stub, &req).unwrap().seismic;
        let c = ses_criteria::DesignCriteria { adoption: ses_criteria::Adoption::Ibc2021, seismic: Some(seismic), ..Default::default() };
        let m = c.motion();
        assert_eq!(m.source, "USGS");
        assert!((m.values.unwrap().sds - 0.64).abs() < 1e-9);
        assert!(m.notes.is_empty(), "{:?}", m.notes);
    }
}
