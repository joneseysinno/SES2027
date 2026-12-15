//! Site data from the site's coordinates (ADR 0014).
//!
//! `fetch` asks public services about the site: the Census geocoder (when
//! only an address is known), the USGS Elevation Point Query Service for
//! the ground elevation, and the USGS 3DEP bare-earth elevation service for
//! two terrain grids around the site (a fine one for small escarpments, a
//! coarse one reaching past 2 miles for the §26.8.1 isolation checks).
//! Each service may fail on its own; what it could not get is a problem on
//! the sheet, not an error.
//!
//! On the graph a fill is a `site_survey` node (where, when) hung off the
//! project by `site.survey`. What it found are `site_observation` nodes
//! (one fetched number each) and `terrain_grid` nodes, all tied to the
//! survey by one `survey.found` hyperedge. A new fill replaces the last
//! one; the ledger keeps the old.

use minicbor::{Decode, Encode};
use serde::Deserialize;
use ses_criteria::site_data::{self, Observation, Survey};
use ses_criteria::topo::{FT_PER_M, TerrainGrid};
use ses_criteria::utah_snow::{self, SnowGrid};
use ses_ports::{Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Record, SesError, SesResult, Tag, spaces};

use super::seismic::{HttpGet, geocode};
use crate::kinds;

const EPQS_URL: &str = "https://epqs.nationalmap.gov/v1/json";
const DEM_URL: &str = "https://elevation.nationalmap.gov/arcgis/rest/services/3DEPElevation/ImageServer/exportImage";

/// Fine grid: 5,000 ft square at 25 ft pixels (finds a 15 ft escarpment).
const FINE: (f64, usize) = (2_500.0, 201);
/// Coarse grid: 34,000 ft square at 170 ft pixels (2 miles past a crest a
/// mile from the site, in every direction).
const COARSE: (f64, usize) = (17_000.0, 201);

/// Where to look. Coordinates win over the address when both are given.
#[derive(Debug, Clone)]
pub struct Where {
    pub address: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

/// Fetch everything the services know about the site.
pub fn fetch(http: &dyn HttpGet, at: &Where, now_ms: i64) -> SesResult<Survey> {
    let (lat, lon, matched) = match (at.latitude, at.longitude) {
        (Some(lat), Some(lon)) => (lat, lon, String::new()),
        _ => geocode(http, &at.address)?,
    };
    if !(lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0) {
        return Err(SesError::Invalid("Latitude and longitude are out of range.".into()));
    }
    let mut s = Survey { lat, lon, matched_address: matched, fetched_at_ms: now_ms, ..Default::default() };
    match elevation(http, lat, lon) {
        Ok(o) => s.observations.push(o),
        Err(e) => s.problems.push(format!("Ground elevation (USGS EPQS): {e}")),
    }
    // The 3DEP image service has the best ground (1 m lidar where flown)
    // but is slow and sometimes times out (504 after 10 s, seen
    // 2026-12-05). Terrain tiles (the same USGS 3DEP data, resampled to
    // about 10 m) answer in under a second. The fine grid tries 3DEP first
    // for small escarpments; the coarse grid needs no more than tiles.
    for (half, n, tiles_first) in [(FINE.0, FINE.1, false), (COARSE.0, COARSE.1, true)] {
        let dep = || terrain(http, lat, lon, half, n).or_else(|_| terrain(http, lat, lon, half, n));
        let tile = || tiles::grid(http, lat, lon, half, n);
        let got = if tiles_first { tile().or_else(|e1| dep().map_err(|e2| format!("{e1}; {e2}"))) } else { dep().or_else(|e1| tile().map_err(|e2| format!("{e1}; {e2}"))) };
        match got {
            Ok(g) => s.grids.push(g),
            Err(e) => s.problems.push(format!("Terrain {:.0} ft around the site: {e}", half)),
        }
    }
    Ok(s)
}

#[derive(Deserialize)]
struct EpqsRoot {
    value: serde_json::Value,
    #[serde(default)]
    resolution: Option<f64>,
}

fn elevation(http: &dyn HttpGet, lat: f64, lon: f64) -> SesResult<Observation> {
    let url = format!("{EPQS_URL}?x={lon:.7}&y={lat:.7}&wkid=4326&units=Feet&includeDate=false");
    let body = http.get(&url)?;
    let root: EpqsRoot = serde_json::from_str(&body)
        .map_err(|e| SesError::Internal(format!("response could not be read: {e}")))?;
    let v = match &root.value {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|v| v.is_finite() && *v > -1500.0 && *v < 30_000.0)
    .ok_or_else(|| SesError::Internal("no elevation at this point".into()))?;
    let service = match root.resolution {
        Some(r) if r > 0.0 => format!("USGS 3DEP (EPQS), {r:.0} m"),
        _ => "USGS 3DEP (EPQS)".into(),
    };
    Ok(Observation { key: site_data::ELEVATION.into(), value: v, unit: "ft".into(), service, url })
}

fn terrain(http: &dyn HttpGet, lat: f64, lon: f64, half_ft: f64, n: usize) -> Result<TerrainGrid, String> {
    terrain_3dep(http, lat, lon, half_ft, n).map_err(|e| format!("USGS 3DEP image service: {e}"))
}

fn terrain_3dep(http: &dyn HttpGet, lat: f64, lon: f64, half_ft: f64, n: usize) -> SesResult<TerrainGrid> {
    let [w, s, e, nn] = TerrainGrid::bbox_around(lat, lon, half_ft);
    let url = format!(
        "{DEM_URL}?bbox={w:.7},{s:.7},{e:.7},{nn:.7}&bboxSR=4326&imageSR=4326&size={n},{n}\
         &format=tiff&pixelType=F32&noDataInterpretation=esriNoDataMatchAny\
         &interpolation=RSP_BilinearInterpolation&f=image"
    );
    let bytes = http.get_bytes(&url)?;
    let img = tiff::read_f32(&bytes).map_err(|e| SesError::Internal(format!("terrain image: {e}")))?;
    let (west, south, east, north) = img.bounds.unwrap_or((w, s, e, nn));
    let elev_ft = img
        .data
        .iter()
        .map(|m| if m.is_finite() && *m > -1500.0 && *m < 10_000.0 { (*m as f64 * FT_PER_M) as f32 } else { f32::NAN })
        .collect::<Vec<_>>();
    if elev_ft.iter().all(|z| z.is_nan()) {
        return Err(SesError::Internal("no terrain data here".into()));
    }
    Ok(TerrainGrid {
        west,
        south,
        east,
        north,
        nx: img.width,
        ny: img.height,
        elev_ft,
        source: "USGS 3DEP image service".into(),
    })
}

/// Terrain tiles: the open "terrarium" elevation tiles on AWS (Mapzen /
/// Linux Foundation, from USGS 3DEP in the US), 256 px Web Mercator PNGs
/// with the elevation in metres as `R*256 + G + B/256 - 32768`.
pub(crate) mod tiles {
    use super::{HttpGet, TerrainGrid};
    use ses_criteria::topo::FT_PER_M;
    use std::collections::HashMap;

    pub const URL: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium";

    fn tile_xy(lat: f64, lon: f64, z: u32) -> (f64, f64) {
        let n = 2f64.powi(z as i32);
        let x = (lon + 180.0) / 360.0 * n;
        let r = lat.to_radians();
        let y = (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
        (x, y)
    }

    /// Ground metres per pixel at a latitude and zoom.
    fn pixel_m(lat: f64, z: u32) -> f64 {
        156_543.033_92 * lat.to_radians().cos() / 2f64.powi(z as i32)
    }

    fn decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
        let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
        d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = d.read_info().map_err(|e| format!("tile is not a PNG: {e}"))?;
        let mut buf = vec![0; r.output_buffer_size().ok_or("tile too large")?];
        let info = r.next_frame(&mut buf).map_err(|e| format!("tile unreadable: {e}"))?;
        let ch = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            other => return Err(format!("tile colour type {other:?}")),
        };
        if info.width != 256 || info.height != 256 {
            return Err("tile is not 256 px".into());
        }
        Ok((0..256 * 256)
            .map(|i| {
                let o = i * ch;
                (buf[o] as f32 * 256.0 + buf[o + 1] as f32 + buf[o + 2] as f32 / 256.0) - 32768.0
            })
            .collect())
    }

    pub fn grid(http: &dyn HttpGet, lat: f64, lon: f64, half_ft: f64, n: usize) -> Result<TerrainGrid, String> {
        let [w, s, e, nn] = TerrainGrid::bbox_around(lat, lon, half_ft);
        // Pixels no larger than half the grid spacing, at most zoom 14
        // (about 7 m at 40°N; the source is about 10 m).
        let spacing_m = 2.0 * half_ft / n as f64 / FT_PER_M;
        let z = (8..=14).find(|z| pixel_m(lat, *z) <= spacing_m / 2.0).unwrap_or(14);
        let (x0, y0) = tile_xy(nn, w, z);
        let (x1, y1) = tile_xy(s, e, z);
        let (tx0, ty0, tx1, ty1) = (x0.floor() as i64, y0.floor() as i64, x1.floor() as i64, y1.floor() as i64);
        if (tx1 - tx0 + 1) * (ty1 - ty0 + 1) > 25 {
            return Err("terrain tiles: area too large".into());
        }
        let mut have: HashMap<(i64, i64), Vec<f32>> = HashMap::new();
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let url = format!("{URL}/{z}/{tx}/{ty}.png");
                let bytes = http.get_bytes(&url).map_err(|e| format!("terrain tiles: {e}"))?;
                have.insert((tx, ty), decode(&bytes).map_err(|e| format!("terrain tiles: {e}"))?);
            }
        }
        // Mosaic pixel value at global pixel (px, py).
        let at = |px: i64, py: i64| -> f32 {
            let (tx, ty) = (px.div_euclid(256), py.div_euclid(256));
            have.get(&(tx, ty)).map(|t| t[(py.rem_euclid(256) * 256 + px.rem_euclid(256)) as usize]).unwrap_or(f32::NAN)
        };
        let mut elev_ft = Vec::with_capacity(n * n);
        for row in 0..n {
            let la = nn - (row as f64 + 0.5) / n as f64 * (nn - s);
            for col in 0..n {
                let lo = w + (col as f64 + 0.5) / n as f64 * (e - w);
                let (x, y) = tile_xy(la, lo, z);
                // Pixel centres sit at +0.5.
                let (gx, gy) = (x * 256.0 - 0.5, y * 256.0 - 0.5);
                let (ix, iy) = (gx.floor() as i64, gy.floor() as i64);
                let (fx, fy) = ((gx - ix as f64) as f32, (gy - iy as f64) as f32);
                let v = at(ix, iy) * (1.0 - fx) * (1.0 - fy)
                    + at(ix + 1, iy) * fx * (1.0 - fy)
                    + at(ix, iy + 1) * (1.0 - fx) * fy
                    + at(ix + 1, iy + 1) * fx * fy;
                elev_ft.push(if v.is_finite() && v > -1500.0 { (v as f64 * FT_PER_M) as f32 } else { f32::NAN });
            }
        }
        Ok(TerrainGrid {
            west: w,
            south: s,
            east: e,
            north: nn,
            nx: n,
            ny: n,
            elev_ft,
            source: format!("Terrain tiles (USGS 3DEP, about 10 m; zoom {z})"),
        })
    }

    /// A tile PNG holding `f(east_px, north_px)` metres. For tests.
    #[cfg(test)]
    pub fn encode(f: impl Fn(u32, u32) -> f64) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 256, 256);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            let mut data = Vec::with_capacity(256 * 256 * 3);
            for y in 0..256 {
                for x in 0..256 {
                    let v = f(x, y) + 32768.0;
                    let r = (v / 256.0).floor();
                    let g = (v - r * 256.0).floor();
                    let b = ((v - r * 256.0 - g) * 256.0).floor();
                    data.extend([r as u8, g as u8, b as u8]);
                }
            }
            w.write_image_data(&data).unwrap();
        }
        out
    }
}

/// A tiny GeoTIFF reader: one band of 32-bit floats, uncompressed, in strips
/// or tiles, either byte order. That is what the 3DEP image service returns
/// for `format=tiff&pixelType=F32`; anything else is refused, not guessed.
pub(crate) mod tiff {
    pub struct Image {
        pub width: usize,
        pub height: usize,
        /// Row-major from the top-left pixel.
        pub data: Vec<f32>,
        /// `(west, south, east, north)` from the GeoTIFF tags.
        pub bounds: Option<(f64, f64, f64, f64)>,
    }

    struct R<'a> {
        b: &'a [u8],
        le: bool,
    }

    impl R<'_> {
        fn u16(&self, at: usize) -> Result<u16, String> {
            let s = self.b.get(at..at + 2).ok_or("truncated")?;
            Ok(if self.le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
        }
        fn u32(&self, at: usize) -> Result<u32, String> {
            let s: [u8; 4] = self.b.get(at..at + 4).ok_or("truncated")?.try_into().unwrap();
            Ok(if self.le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) })
        }
        fn f64(&self, at: usize) -> Result<f64, String> {
            let s: [u8; 8] = self.b.get(at..at + 8).ok_or("truncated")?.try_into().unwrap();
            Ok(if self.le { f64::from_le_bytes(s) } else { f64::from_be_bytes(s) })
        }
        fn f32(&self, at: usize) -> Result<f32, String> {
            Ok(f32::from_bits(self.u32(at)?))
        }
    }

    struct Tag {
        typ: u16,
        count: usize,
        /// Offset of the value (inline or pointed to).
        at: usize,
    }

    fn size(typ: u16) -> usize {
        match typ {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => 1,
        }
    }

    impl Tag {
        fn uints(&self, r: &R) -> Result<Vec<usize>, String> {
            (0..self.count)
                .map(|i| match self.typ {
                    3 => r.u16(self.at + 2 * i).map(|v| v as usize),
                    4 => r.u32(self.at + 4 * i).map(|v| v as usize),
                    _ => Err(format!("tag type {} is not an integer", self.typ)),
                })
                .collect()
        }
        fn doubles(&self, r: &R) -> Result<Vec<f64>, String> {
            if self.typ != 12 {
                return Err("tag is not double".into());
            }
            (0..self.count).map(|i| r.f64(self.at + 8 * i)).collect()
        }
    }

    pub fn read_f32(b: &[u8]) -> Result<Image, String> {
        let le = match b.get(0..4) {
            Some([0x49, 0x49, 42, 0]) => true,
            Some([0x4d, 0x4d, 0, 42]) => false,
            _ => {
                let head = String::from_utf8_lossy(&b[..b.len().min(200)]).to_string();
                return Err(format!("not a TIFF (service said: {})", head.trim()));
            }
        };
        let r = R { b, le };
        let ifd = r.u32(4)? as usize;
        let n = r.u16(ifd)? as usize;
        let mut tags = std::collections::HashMap::new();
        for i in 0..n {
            let o = ifd + 2 + 12 * i;
            let (id, typ, count) = (r.u16(o)?, r.u16(o + 2)?, r.u32(o + 4)? as usize);
            let at = if size(typ) * count <= 4 { o + 8 } else { r.u32(o + 8)? as usize };
            tags.insert(id, Tag { typ, count, at });
        }
        let one = |id: u16| -> Result<Option<usize>, String> {
            match tags.get(&id) {
                Some(t) => Ok(t.uints(&r)?.first().copied()),
                None => Ok(None),
            }
        };
        let width = one(256)?.ok_or("no width")?;
        let height = one(257)?.ok_or("no height")?;
        if one(258)?.unwrap_or(1) != 32 || one(339)?.unwrap_or(1) != 3 {
            return Err("not 32-bit float samples".into());
        }
        if one(277)?.unwrap_or(1) != 1 {
            return Err("more than one band".into());
        }
        if one(259)?.unwrap_or(1) != 1 {
            return Err("compressed TIFF is not supported".into());
        }
        let mut data = vec![f32::NAN; width * height];
        if let (Some(tw), Some(th), Some(offs)) = (one(322)?, one(323)?, tags.get(&324)) {
            let offs = offs.uints(&r)?;
            let across = width.div_ceil(tw);
            for (k, off) in offs.iter().enumerate() {
                let (tx, ty) = (k % across, k / across);
                for y in 0..th {
                    let row = ty * th + y;
                    if row >= height {
                        break;
                    }
                    for x in 0..tw {
                        let col = tx * tw + x;
                        if col >= width {
                            break;
                        }
                        data[row * width + col] = r.f32(off + 4 * (y * tw + x))?;
                    }
                }
            }
        } else if let Some(offs) = tags.get(&273) {
            let offs = offs.uints(&r)?;
            let rows = one(278)?.unwrap_or(height);
            for (k, off) in offs.iter().enumerate() {
                for y in 0..rows {
                    let row = k * rows + y;
                    if row >= height {
                        break;
                    }
                    for x in 0..width {
                        data[row * width + x] = r.f32(off + 4 * (y * width + x))?;
                    }
                }
            }
        } else {
            return Err("no strips or tiles".into());
        }
        // GeoTIFF: ModelPixelScale (33550) and ModelTiepoint (33922),
        // raster pixel-is-area (the tie point is a pixel corner).
        let bounds = match (tags.get(&33550), tags.get(&33922)) {
            (Some(sc), Some(tp)) => {
                let sc = sc.doubles(&r)?;
                let tp = tp.doubles(&r)?;
                if sc.len() >= 2 && tp.len() >= 6 {
                    let west = tp[3] - tp[0] * sc[0];
                    let north = tp[4] + tp[1] * sc[1];
                    Some((west, north - height as f64 * sc[1], west + width as f64 * sc[0], north))
                } else {
                    None
                }
            }
            _ => None,
        };
        Ok(Image { width, height, data, bounds })
    }

    /// Write an uncompressed, stripped, little-endian float TIFF with
    /// GeoTIFF bounds. For tests.
    #[cfg(test)]
    pub fn write_f32(width: usize, height: usize, data: &[f32], bounds: (f64, f64, f64, f64)) -> Vec<u8> {
        let (w, s, e, n) = bounds;
        let mut out = vec![0x49, 0x49, 42, 0, 8, 0, 0, 0];
        let tags: Vec<(u16, u16, u32, u32)> = vec![];
        let _ = tags;
        let entries = 10u16;
        let ifd_len = 2 + 12 * entries as usize + 4;
        let scale_at = 8 + ifd_len;
        let tie_at = scale_at + 24;
        let data_at = tie_at + 48;
        let mut ifd = Vec::new();
        ifd.extend(entries.to_le_bytes());
        let mut tag = |id: u16, typ: u16, count: u32, v: u32| {
            ifd.extend(id.to_le_bytes());
            ifd.extend(typ.to_le_bytes());
            ifd.extend(count.to_le_bytes());
            ifd.extend(v.to_le_bytes());
        };
        tag(256, 4, 1, width as u32);
        tag(257, 4, 1, height as u32);
        tag(258, 3, 1, 32);
        tag(259, 3, 1, 1);
        tag(273, 4, 1, data_at as u32);
        tag(277, 3, 1, 1);
        tag(278, 4, 1, height as u32);
        tag(339, 3, 1, 3);
        tag(33550, 12, 3, scale_at as u32);
        tag(33922, 12, 6, tie_at as u32);
        ifd.extend(0u32.to_le_bytes());
        out.extend(ifd);
        for v in [(e - w) / width as f64, (n - s) / height as f64, 0.0] {
            out.extend(v.to_le_bytes());
        }
        for v in [0.0, 0.0, 0.0, w, n, 0.0] {
            out.extend(v.to_le_bytes());
        }
        for v in data {
            out.extend(v.to_le_bytes());
        }
        out
    }
}

// --- graph -----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
struct SurveyRec {
    #[n(0)]
    lat: f64,
    #[n(1)]
    lon: f64,
    #[n(2)]
    matched_address: String,
    #[n(3)]
    fetched_at_ms: i64,
    #[n(4)]
    problems: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
struct ObservationRec {
    #[n(0)]
    key: String,
    #[n(1)]
    value: f64,
    #[n(2)]
    unit: String,
    #[n(3)]
    service: String,
    #[n(4)]
    url: String,
}

/// Elevations as little-endian f32 bytes, ft, row-major from the north-west.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
struct GridRec {
    #[n(0)]
    west: f64,
    #[n(1)]
    south: f64,
    #[n(2)]
    east: f64,
    #[n(3)]
    north: f64,
    #[n(4)]
    nx: u32,
    #[n(5)]
    ny: u32,
    #[n(6)]
    #[cbor(with = "minicbor::bytes")]
    elev_ft: Vec<u8>,
    /// Which service made the grid.
    #[n(7)]
    source: String,
}

impl From<&TerrainGrid> for GridRec {
    fn from(g: &TerrainGrid) -> Self {
        Self {
            west: g.west,
            south: g.south,
            east: g.east,
            north: g.north,
            nx: g.nx as u32,
            ny: g.ny as u32,
            elev_ft: g.elev_ft.iter().flat_map(|z| z.to_le_bytes()).collect(),
            source: g.source.clone(),
        }
    }
}

impl From<GridRec> for TerrainGrid {
    fn from(g: GridRec) -> Self {
        Self {
            west: g.west,
            south: g.south,
            east: g.east,
            north: g.north,
            nx: g.nx as usize,
            ny: g.ny as usize,
            elev_ft: g.elev_ft.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
            source: g.source,
        }
    }
}

/// The Utah Snow Load Study grid as kept in the library (space
/// `hazard_grid`): coordinates as f64 and values as f32, little-endian.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub(crate) struct SnowGridRec {
    /// Dataset key (`usu-utah-snow-2018`), also the tag it is found by.
    #[n(0)]
    key: String,
    /// Where it was downloaded from.
    #[n(1)]
    source_url: String,
    /// The publisher's "last updated" date.
    #[n(2)]
    dataset_date: String,
    #[n(3)]
    fetched_at_ms: i64,
    #[n(4)]
    #[cbor(with = "minicbor::bytes")]
    lats: Vec<u8>,
    #[n(5)]
    #[cbor(with = "minicbor::bytes")]
    lons: Vec<u8>,
    /// Ground snow load, psf.
    #[n(6)]
    #[cbor(with = "minicbor::bytes")]
    psf: Vec<u8>,
    /// Grid cell elevation, m.
    #[n(7)]
    #[cbor(with = "minicbor::bytes")]
    elev_m: Vec<u8>,
}

/// Tag numbers of `hazard_grid` (forever, like CBOR fields).
const TAG_DATASET: u32 = Tag::FIRST_KEY;

impl Record for SnowGridRec {
    fn tags(&self) -> Vec<Tag> {
        vec![Tag::text(TAG_DATASET, &self.key)]
    }
}

impl SnowGridRec {
    fn new(g: &SnowGrid, now_ms: i64) -> Self {
        Self {
            key: utah_snow::DATASET_KEY.into(),
            source_url: utah_snow::SNOW_URL.into(),
            dataset_date: utah_snow::DATASET_DATE.into(),
            fetched_at_ms: now_ms,
            lats: g.lats.iter().flat_map(|v| v.to_le_bytes()).collect(),
            lons: g.lons.iter().flat_map(|v| v.to_le_bytes()).collect(),
            psf: g.psf.iter().flat_map(|v| v.to_le_bytes()).collect(),
            elev_m: g.elev_m.iter().flat_map(|v| v.to_le_bytes()).collect(),
        }
    }

    fn grid(&self) -> Result<SnowGrid, String> {
        let f64s = |b: &[u8]| b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>();
        let f32s = |b: &[u8]| b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>();
        let g = SnowGrid { lats: f64s(&self.lats), lons: f64s(&self.lons), psf: f32s(&self.psf), elev_m: f32s(&self.elev_m) };
        let n = g.lats.len() * g.lons.len();
        if g.lats.len() < 2 || g.lons.len() < 2 || g.psf.len() != n || !(g.elev_m.is_empty() || g.elev_m.len() == n) {
            return Err("the stored snow grid is damaged".into());
        }
        Ok(g)
    }
}

/// The stored Utah snow grid, if this install has downloaded it.
pub(crate) fn stored_snow_grid(graph: &dyn Graph) -> SesResult<Option<(SnowGrid, NodeRef)>> {
    for node in graph.find_tag(spaces::HAZARD_GRID, Tag::text(TAG_DATASET, utah_snow::DATASET_KEY))? {
        if let Some(rec) = graph.get_record::<SnowGridRec>(&node)?
            && rec.key == utah_snow::DATASET_KEY
        {
            return rec.grid().map(|g| Some((g, node))).map_err(SesError::Internal);
        }
    }
    Ok(None)
}

/// Download the published grid (two files, about 26 MB together).
pub(crate) fn download_snow_grid(http: &dyn HttpGet) -> Result<SnowGrid, String> {
    let text = |url: &str| -> Result<String, String> {
        let b = http.get_bytes(url).map_err(|e| format!("{url}: {e}"))?;
        String::from_utf8(b).map_err(|_| format!("{url}: not text"))
    };
    let snow = text(utah_snow::SNOW_URL)?;
    let elev = text(utah_snow::ELEV_URL)?;
    SnowGrid::from_usu_json(&snow, Some(&elev))
}

/// Ops that keep a downloaded grid in the library.
pub(crate) fn snow_grid_ops(graph: &dyn Graph, g: &SnowGrid, now_ms: i64) -> SesResult<(Vec<Op>, NodeRef)> {
    let node = graph.alloc_node(spaces::HAZARD_GRID)?;
    Ok((vec![Op::put_record(node, &SnowGridRec::new(g, now_ms))?], node))
}

/// The project's current survey node.
pub(crate) fn survey_node(graph: &dyn Graph, project: &NodeRef) -> SesResult<Option<NodeRef>> {
    Ok(graph.follow(project, kinds::SITE_SURVEY, "survey")?)
}

/// The project's last fill and the node of each thing it found, keyed like
/// the proposals (`site/elevation`, and `terrain` for the grids).
pub(crate) fn load(graph: &dyn Graph, project: &NodeRef) -> SesResult<Option<(Survey, Vec<(String, NodeRef)>)>> {
    let Some(node) = survey_node(graph, project)? else {
        return Ok(None);
    };
    let Some(rec) = graph.get_cbor::<SurveyRec>(&node)? else {
        return Ok(None);
    };
    let mut s = Survey {
        lat: rec.lat,
        lon: rec.lon,
        matched_address: rec.matched_address,
        fetched_at_ms: rec.fetched_at_ms,
        problems: rec.problems,
        ..Default::default()
    };
    let mut nodes = Vec::new();
    let mut grids: Vec<(f64, TerrainGrid)> = Vec::new();
    for edge in graph.edges_at(&node, Some(kinds::SURVEY_FOUND))? {
        for item in edge.endpoints.iter().filter(|e| e.role == "item").map(|e| e.node) {
            if item.space == spaces::SITE_OBSERVATION.id {
                if let Some(o) = graph.get_cbor::<ObservationRec>(&item)? {
                    nodes.push((o.key.clone(), item));
                    s.observations.push(Observation { key: o.key, value: o.value, unit: o.unit, service: o.service, url: o.url });
                }
            } else if item.space == spaces::TERRAIN_GRID.id
                && let Some(g) = graph.get_cbor::<GridRec>(&item)?
            {
                nodes.push(("terrain".into(), item));
                let g = TerrainGrid::from(g);
                grids.push((g.spacing_ft(), g));
            }
        }
    }
    grids.sort_by(|a, b| a.0.total_cmp(&b.0));
    s.grids = grids.into_iter().map(|(_, g)| g).collect();
    s.observations.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(Some((s, nodes)))
}

/// Ops that make `survey` the project's current one, removing the last.
/// `grid` is the library grid the snow observations were read from.
pub(crate) fn save_ops(graph: &dyn Graph, project: NodeRef, survey: &Survey, grid: Option<NodeRef>) -> SesResult<Vec<Op>> {
    let mut ops = Vec::new();
    if let Some(old) = survey_node(graph, &project)? {
        let mut gone = vec![old];
        for edge in graph.edges_at(&old, Some(kinds::SURVEY_FOUND))? {
            gone.extend(edge.endpoints.iter().filter(|e| e.role == "item").map(|e| e.node));
        }
        let mut seen = std::collections::HashSet::new();
        for n in &gone {
            for e in graph.edges_at(n, None)? {
                if seen.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
        }
        ops.extend(gone.into_iter().map(|node| Op::Delete { node }));
    }
    let node = graph.alloc_node(spaces::SITE_SURVEY)?;
    ops.push(Op::put_cbor(
        node,
        &SurveyRec {
            lat: survey.lat,
            lon: survey.lon,
            matched_address: survey.matched_address.clone(),
            fetched_at_ms: survey.fetched_at_ms,
            problems: survey.problems.clone(),
        },
    )?);
    ops.push(Op::Link(NewEdge::new(
        kinds::SITE_SURVEY,
        vec![Endpoint::new("project", project), Endpoint::new("survey", node)],
    )));
    let mut found = vec![Endpoint::new("survey", node)];
    for o in &survey.observations {
        let n = graph.alloc_node(spaces::SITE_OBSERVATION)?;
        ops.push(Op::put_cbor(
            n,
            &ObservationRec { key: o.key.clone(), value: o.value, unit: o.unit.clone(), service: o.service.clone(), url: o.url.clone() },
        )?);
        if let Some(g) = grid
            && o.key.starts_with(site_data::SNOW_PG)
        {
            ops.push(Op::Link(NewEdge::new(
                kinds::OBSERVATION_READ,
                vec![Endpoint::new("observation", n), Endpoint::new("grid", g)],
            )));
        }
        found.push(Endpoint::new("item", n));
    }
    for g in &survey.grids {
        let n = graph.alloc_node(spaces::TERRAIN_GRID)?;
        ops.push(Op::put_cbor(n, &GridRec::from(g))?);
        found.push(Endpoint::new("item", n));
    }
    if found.len() > 1 {
        ops.push(Op::Link(NewEdge::new(kinds::SURVEY_FOUND, found)));
    }
    Ok(ops)
}

/// Evidence for each accepted proposal: the observation for an observed
/// value, the terrain grids for Kzt. Used by the value nodes' `value.from`.
pub(crate) fn evidence(proposal: &str, nodes: &[(String, NodeRef)]) -> Vec<NodeRef> {
    let want = if proposal == site_data::KZT { "terrain" } else { proposal };
    nodes.iter().filter(|(k, _)| k == want).map(|(_, n)| *n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiff_round_trip_keeps_values_and_bounds() {
        let data: Vec<f32> = (0..12).map(|i| i as f32 * 1.5).collect();
        let b = tiff::write_f32(4, 3, &data, (-112.0, 40.0, -111.0, 41.0));
        let img = tiff::read_f32(&b).unwrap();
        assert_eq!((img.width, img.height), (4, 3));
        assert_eq!(img.data, data);
        let (w, s, e, n) = img.bounds.unwrap();
        assert!((w + 112.0).abs() < 1e-12 && (s - 40.0).abs() < 1e-12 && (e + 111.0).abs() < 1e-12 && (n - 41.0).abs() < 1e-12);
    }

    #[test]
    fn terrain_tiles_decode_to_feet() {
        let png = tiles::encode(|x, _| 1000.0 + x as f64 * 0.5);
        struct One(Vec<u8>);
        impl HttpGet for One {
            fn get(&self, _: &str) -> SesResult<String> {
                Err(SesError::Internal("text".into()))
            }
            fn get_bytes(&self, _: &str) -> SesResult<Vec<u8>> {
                Ok(self.0.clone())
            }
        }
        let g = tiles::grid(&One(png), 40.5, -111.5, 2_500.0, 51).unwrap();
        let mid = g.elev_ft[25 * 51 + 25] as f64;
        assert!(mid > 1000.0 * 3.28 && mid < 1128.0 * 3.29, "{mid}");
        assert!(g.source.starts_with("Terrain tiles"));
    }

    #[test]
    fn html_error_page_is_reported_not_parsed() {
        let err = tiff::read_f32(b"<html>502 Bad Gateway</html>").err().unwrap();
        assert!(err.contains("502"), "{err}");
    }
}

// --- service ---------------------------------------------------------------

use crate::dto::{SiteDataDto, SiteDataQuery, SiteFillRequest};
use ses_ports::Principal;

impl super::AnalysisService {
    /// The project's last fill, evaluated with its criteria (and the
    /// exposure the screen is editing, when given).
    pub fn site_data(&self, p: &Principal, project: NodeRef, q: SiteDataQuery) -> SesResult<SiteDataDto> {
        self.check_project_access(p, project, false)?;
        let mut c = self.load_criteria(project)?;
        if let Some(e) = q.exposure.as_deref() {
            c.wind_site.wind_exposure = ses_criteria::WindExposure::from_id(e);
        }
        let Some((survey, _)) = load(self.graph.as_ref(), &project)? else {
            return Ok(SiteDataDto { sheet: None });
        };
        let sheet = super::criteria::with_frame(self.graph.as_ref(), &c, |f| site_data::site_data_sheet(&c, &survey, f))?;
        Ok(SiteDataDto { sheet: Some(sheet) })
    }

    /// Fetch site data from the coordinates (or the address) and keep it as
    /// the project's survey. The criteria do not change: the screen shows
    /// what was found as proposals to accept.
    pub fn fill_site_data(&self, p: &Principal, project: NodeRef, req: SiteFillRequest, q: SiteDataQuery) -> SesResult<SiteDataDto> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden("Only engineers can fetch site data.".into()));
        }
        self.check_project_access(p, project, true)?;
        let at = Where { address: req.address, latitude: req.latitude, longitude: req.longitude };
        // The services are slow (terrain images take seconds): fetch
        // before taking the write lock.
        let now = ses_ports::now_ms();
        let mut survey = fetch(self.http.as_ref(), &at, now)?;
        // Utah ground snow load (ADR 0071): read offline from the study's
        // grid, downloaded into the library the first time it is needed.
        let mut snow_grid = None;
        if utah_snow::in_utah(survey.lat, survey.lon) {
            match self.utah_snow_grid(now) {
                Ok((g, node)) => match g.read(survey.lat, survey.lon) {
                    Some(r) => {
                        survey.observations.extend(utah_snow::observations(&r));
                        snow_grid = Some(node);
                    }
                    None => survey.problems.push("Ground snow load (Utah Snow Load Study): the site is outside the grid.".into()),
                },
                Err(e) => survey.problems.push(format!("Ground snow load (Utah Snow Load Study): {e}")),
            }
        }
        {
            let _lock = self.graph.command();
            let ops = save_ops(self.graph.as_ref(), project, &survey, snow_grid)?;
            self.graph.apply(ops)?;
        }
        let version = survey_node(self.graph.as_ref(), &project)?
            .map(|n| self.graph.version(&n))
            .transpose()?
            .unwrap_or(0);
        self.changes.changed(&crate::keys::site_data(project), version);
        self.site_data(p, project, q)
    }

    /// The library's Utah snow grid, downloaded and kept on first use.
    fn utah_snow_grid(&self, now_ms: i64) -> Result<(SnowGrid, NodeRef), String> {
        if let Some(found) = stored_snow_grid(self.graph.as_ref()).map_err(|e| e.to_string())? {
            return Ok(found);
        }
        // Slow (two large files): fetch before the write lock.
        let g = download_snow_grid(self.http.as_ref())?;
        let _lock = self.graph.command();
        // Another fill may have stored it while this one downloaded.
        if let Some(found) = stored_snow_grid(self.graph.as_ref()).map_err(|e| e.to_string())? {
            return Ok(found);
        }
        let (ops, node) = snow_grid_ops(self.graph.as_ref(), &g, now_ms).map_err(|e| e.to_string())?;
        self.graph.apply(ops).map_err(|e| e.to_string())?;
        Ok((g, node))
    }
}
