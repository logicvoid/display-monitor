//! Minimal EDID / CTA-861 / DisplayID parser (port of the Python `edid.py`).
//!
//! Extracts every video mode a monitor advertises in its EDID so that what the
//! *monitor* supports can be reported independently of what the graphics
//! driver offers.
//!
//! Covered: base block (established, standard, detailed timings, range limits,
//! name, serial), CTA-861 video data blocks (incl. YCbCr 4:2:0-only) and
//! detailed timings, DisplayID 1.x type I and DisplayID 2.0 type VII timings.
//! Not covered: HDMI VSDB legacy 4K VICs, other DisplayID timing types, VESA
//! VTB-EXT, and modes only implied by the range limits (GTF / CVT).
//! Refresh rates taken from a VIC are nominal (59.94 Hz is listed as 60).

use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMode {
    pub width: u32,
    pub height: u32,
    pub hz: f64,
    pub interlaced: bool,
    pub source: String,
}

impl VideoMode {
    fn new(width: u32, height: u32, hz: f64, interlaced: bool, source: &str) -> Self {
        Self { width, height, hz, interlaced, source: source.to_string() }
    }

    fn pixels(&self) -> u64 {
        self.width as u64 * self.height as u64
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RangeLimits {
    pub min_v_hz: u32,
    pub max_v_hz: u32,
    pub min_h_khz: u32,
    pub max_h_khz: u32,
    pub max_pclk_mhz: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edid {
    pub version: String,
    pub manufacturer: String,
    pub product_code: u16,
    pub name: String,
    /// Serial number string from the 0xFF descriptor, if present.
    pub serial_text: String,
    /// 32-bit numeric serial from the base block (0 = unset).
    pub serial_number: u32,
    pub manufacture_year: Option<u32>,
    pub manufacture_week: Option<u32>,
    pub digital_input: bool,
    /// Bits per colour channel (EDID 1.4+ digital inputs only).
    pub bit_depth: Option<u32>,
    /// Video interface declared by an EDID 1.4 digital input (HDMI, DisplayPort...).
    pub interface: Option<String>,
    pub width_cm: Option<u32>,
    pub height_cm: Option<u32>,
    pub gamma: Option<f64>,
    pub preferred: Option<VideoMode>,
    pub modes: Vec<VideoMode>,
    pub limits: Option<RangeLimits>,
    pub extension_blocks: u32,
    pub notes: Vec<String>,
}

// ---- CTA-861 video identification codes ------------------------------------
// (first VIC, width, height, interlaced, refresh rate of each consecutive VIC)
const R7: &[u32] = &[24, 25, 30, 50, 60, 100, 120];
const R8: &[u32] = &[24, 25, 30, 48, 50, 60, 100, 120];

type VicGroup = (u32, u32, u32, bool, &'static [u32]);

// Pixel-repeated legacy modes (VIC 6-13, 21-28, 35-38, ...) are intentionally left out.
const VIC_GROUPS: &[VicGroup] = &[
    (1, 640, 480, false, &[60]),
    (2, 720, 480, false, &[60, 60]),
    (4, 1280, 720, false, &[60]),
    (5, 1920, 1080, true, &[60]),
    (14, 1440, 480, false, &[60, 60]),
    (16, 1920, 1080, false, &[60]),
    (17, 720, 576, false, &[50, 50]),
    (19, 1280, 720, false, &[50]),
    (20, 1920, 1080, true, &[50]),
    (29, 1440, 576, false, &[50, 50]),
    (31, 1920, 1080, false, &[50, 24, 25, 30]),
    (39, 1920, 1080, true, &[50, 100]),
    (41, 1280, 720, false, &[100]),
    (42, 720, 576, false, &[100, 100]),
    (46, 1920, 1080, true, &[120]),
    (47, 1280, 720, false, &[120]),
    (48, 720, 480, false, &[120, 120]),
    (52, 720, 576, false, &[200, 200]),
    (56, 720, 480, false, &[240, 240]),
    (60, 1280, 720, false, &[24, 25, 30]),
    (63, 1920, 1080, false, &[120, 100]),
    (65, 1280, 720, false, R7),
    (72, 1920, 1080, false, R7),
    (79, 1680, 720, false, R7),
    (86, 2560, 1080, false, R7),
    (93, 3840, 2160, false, &[24, 25, 30, 50, 60]),
    (98, 4096, 2160, false, &[24, 25, 30, 50, 60]),
    (103, 3840, 2160, false, &[24, 25, 30, 50, 60]),
    (108, 1280, 720, false, &[48, 48]),
    (110, 1680, 720, false, &[48]),
    (111, 1920, 1080, false, &[48, 48]),
    (113, 2560, 1080, false, &[48]),
    (114, 3840, 2160, false, &[48]),
    (115, 4096, 2160, false, &[48]),
    (116, 3840, 2160, false, &[48]),
    (117, 3840, 2160, false, &[100, 120, 100, 120]),
    (121, 5120, 2160, false, &[24, 25, 30, 48, 50, 60, 100]),
    (193, 5120, 2160, false, &[120]),
    (194, 7680, 4320, false, R8),
    (202, 7680, 4320, false, R8),
    (210, 10240, 4320, false, R8),
    (218, 4096, 2160, false, &[100, 120]),
];

fn vic_lookup(vic: u32) -> Option<(u32, u32, u32, bool)> {
    for &(first, w, h, interlaced, rates) in VIC_GROUPS {
        if vic >= first && ((vic - first) as usize) < rates.len() {
            return Some((w, h, rates[(vic - first) as usize], interlaced));
        }
    }
    None
}

const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

// Established timings I/II: (byte offset, bit, width, height, hz, interlaced)
const ESTABLISHED: &[(usize, u8, u32, u32, u32, bool)] = &[
    (35, 7, 720, 400, 70, false),
    (35, 6, 720, 400, 88, false),
    (35, 5, 640, 480, 60, false),
    (35, 4, 640, 480, 67, false),
    (35, 3, 640, 480, 72, false),
    (35, 2, 640, 480, 75, false),
    (35, 1, 800, 600, 56, false),
    (35, 0, 800, 600, 60, false),
    (36, 7, 800, 600, 72, false),
    (36, 6, 800, 600, 75, false),
    (36, 5, 832, 624, 75, false),
    (36, 4, 1024, 768, 87, true),
    (36, 3, 1024, 768, 60, false),
    (36, 2, 1024, 768, 70, false),
    (36, 1, 1024, 768, 75, false),
    (36, 0, 1280, 1024, 75, false),
    (37, 7, 1152, 870, 75, false),
];

/// Bounds-tolerant slice (Python-style): never panics on short input.
fn sl(b: &[u8], from: usize, to: usize) -> &[u8] {
    let to = to.min(b.len());
    let from = from.min(to);
    &b[from..to]
}

// ---- Individual block parsers ---------------------------------------------
/// Parse an 18-byte detailed timing descriptor.
fn parse_dtd(d: &[u8], source: &str) -> Option<VideoMode> {
    if d.len() < 18 {
        return None;
    }
    let pclk = ((d[1] as u64) << 8 | d[0] as u64) * 10_000;
    if pclk == 0 {
        return None;
    }
    let h_act = d[2] as u32 | ((d[4] as u32 & 0xF0) << 4);
    let h_blk = d[3] as u32 | ((d[4] as u32 & 0x0F) << 8);
    let v_act = d[5] as u32 | ((d[7] as u32 & 0xF0) << 4);
    let v_blk = d[6] as u32 | ((d[7] as u32 & 0x0F) << 8);
    let (h_tot, v_tot) = (h_act + h_blk, v_act + v_blk);
    if h_act == 0 || v_act == 0 || h_tot == 0 || v_tot == 0 {
        return None;
    }
    if d[17] & 0x80 != 0 {
        // Interlaced: v_* are per field, the frame has a half extra line.
        let hz = 2.0 * pclk as f64 / (h_tot as f64 * (2.0 * v_tot as f64 + 1.0));
        return Some(VideoMode::new(h_act, v_act * 2, hz, true, source));
    }
    let hz = pclk as f64 / (h_tot as f64 * v_tot as f64);
    Some(VideoMode::new(h_act, v_act, hz, false, source))
}

fn parse_range_limits(d: &[u8], rev: u8) -> RangeLimits {
    let (mut min_v, mut max_v, mut min_h, mut max_h) =
        (d[5] as u32, d[6] as u32, d[7] as u32, d[8] as u32);
    if rev >= 4 {
        // EDID 1.4 offset flags
        let v_flag = d[4] & 0x03;
        let h_flag = (d[4] >> 2) & 0x03;
        match v_flag {
            3 => {
                min_v += 255;
                max_v += 255;
            }
            2 => max_v += 255,
            _ => {}
        }
        match h_flag {
            3 => {
                min_h += 255;
                max_h += 255;
            }
            2 => max_h += 255,
            _ => {}
        }
    }
    RangeLimits {
        min_v_hz: min_v,
        max_v_hz: max_v,
        min_h_khz: min_h,
        max_h_khz: max_h,
        max_pclk_mhz: if d[9] == 0xFF { None } else { Some(d[9] as u32 * 10) },
    }
}

fn svd_to_mode(b: u8, source: &str) -> Option<VideoMode> {
    // Bit 7 = "native" flag for VIC 1-64.
    let vic = if (129..=192).contains(&b) { b & 0x7F } else { b };
    let (w, h, hz, interlaced) = vic_lookup(vic as u32)?;
    Some(VideoMode::new(w, h, hz as f64, interlaced, source))
}

fn parse_cta(blk: &[u8], detailed: &mut Vec<VideoMode>, vics: &mut Vec<VideoMode>) {
    let dtd_offset = blk[2] as usize;
    if dtd_offset == 0 {
        return;
    }
    if blk[1] >= 3 {
        // Data block collection exists from revision 3 on.
        let mut i = 4;
        while i < dtd_offset && i < 127 {
            let tag = blk[i] >> 5;
            let length = (blk[i] & 0x1F) as usize;
            let payload = sl(blk, i + 1, i + 1 + length);
            if tag == 2 {
                // Video data block
                vics.extend(payload.iter().filter_map(|&b| svd_to_mode(b, "cta-vic")));
            } else if tag == 7 && payload.first() == Some(&14) {
                // YCbCr 4:2:0-only video data block
                vics.extend(payload[1..].iter().filter_map(|&b| svd_to_mode(b, "cta-vic-420")));
            }
            i += 1 + length;
        }
    }
    let mut j = dtd_offset;
    while j + 18 <= 127 {
        let d = &blk[j..j + 18];
        if d[0] == 0 && d[1] == 0 {
            break;
        }
        if let Some(m) = parse_dtd(d, "cta-dtd") {
            detailed.push(m);
        }
        j += 18;
    }
}

/// DisplayID in an EDID extension: type I (1.x, tag 0x03) / type VII (2.0, tag 0x22).
fn parse_displayid(blk: &[u8], detailed: &mut Vec<VideoMode>) {
    let version = blk[1];
    let end = (5 + blk[2] as usize).min(127);
    let is_v2 = version >= 0x20;
    let wanted = if is_v2 { 0x22 } else { 0x03 };
    let mut i = 5;
    while i + 3 <= end {
        let tag = blk[i];
        let length = blk[i + 2] as usize;
        let payload = sl(blk, i + 3, i + 3 + length);
        if tag == wanted {
            for p in payload.chunks_exact(20) {
                let raw_clock = p[0] as u64 | (p[1] as u64) << 8 | (p[2] as u64) << 16;
                let pclk = (raw_clock + 1) * if is_v2 { 1_000 } else { 10_000 };
                let h_act = (p[4] as u32 | (p[5] as u32) << 8) + 1;
                let h_blk = (p[6] as u32 | (p[7] as u32) << 8) + 1;
                let v_act = (p[12] as u32 | (p[13] as u32) << 8) + 1;
                let v_blk = (p[14] as u32 | (p[15] as u32) << 8) + 1;
                let (h_tot, v_tot) = (h_act + h_blk, v_act + v_blk);
                // Treated as progressive: modern DisplayID panels are, and a wrong
                // interlace guess would wrongly drop the mode from the maxima.
                let hz = pclk as f64 / (h_tot as f64 * v_tot as f64);
                detailed.push(VideoMode::new(h_act, v_act, hz, false, "displayid"));
            }
        }
        i += 3 + length;
    }
}

fn ascii_descriptor(d: &[u8]) -> String {
    let text = sl(d, 5, 18);
    let end = text.iter().position(|&c| c == b'\n').unwrap_or(text.len());
    String::from_utf8_lossy(&text[..end]).trim().to_string()
}

fn interface_name(code: u8) -> Option<&'static str> {
    match code {
        1 => Some("DVI"),
        2 => Some("HDMI-a"),
        3 => Some("HDMI-b"),
        4 => Some("MDDI"),
        5 => Some("DisplayPort"),
        _ => None,
    }
}

// ---- Entry point -----------------------------------------------------------
/// Parse a raw EDID blob. Returns an error message if it is not a valid EDID.
pub fn parse_edid(data: &[u8]) -> Result<Edid, String> {
    if data.len() < 128 || data[..8] != HEADER {
        return Err("not a valid EDID (bad header)".to_string());
    }

    let mut notes: Vec<String> = Vec::new();
    if data[..128].iter().fold(0u8, |a, &b| a.wrapping_add(b)) != 0 {
        notes.push("base block checksum mismatch".to_string());
    }

    let (ver, rev) = (data[18], data[19]);
    let mfg_raw = (data[8] as u16) << 8 | data[9] as u16;
    let manufacturer: String = [10, 5, 0]
        .iter()
        .map(|s| char::from((((mfg_raw >> s) & 0x1F) as u8).wrapping_add(64)))
        .collect();
    let product_code = data[10] as u16 | (data[11] as u16) << 8;
    let serial_number = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);

    let mut name = String::new();
    let mut serial_text = String::new();
    let mut preferred: Option<VideoMode> = None;
    let mut limits: Option<RangeLimits> = None;
    let mut detailed: Vec<VideoMode> = Vec::new();
    let mut vics: Vec<VideoMode> = Vec::new();

    // Base block descriptors (4 x 18 bytes)
    for off in [54usize, 72, 90, 108] {
        let d = &data[off..off + 18];
        if d[0] != 0 || d[1] != 0 {
            if let Some(m) = parse_dtd(d, "detailed") {
                if off == 54 {
                    preferred = Some(m.clone()); // the first DTD is the preferred timing
                }
                detailed.push(m);
            }
        } else {
            match d[3] {
                0xFC => name = ascii_descriptor(d),
                0xFF => serial_text = ascii_descriptor(d),
                0xFD => limits = Some(parse_range_limits(d, rev)),
                _ => {}
            }
        }
    }

    // Extension blocks
    let ext_count = data[126] as usize;
    for k in 1..=ext_count {
        let blk = sl(data, 128 * k, 128 * (k + 1));
        if blk.len() < 128 {
            notes.push("EDID truncated: extension block missing".to_string());
            break;
        }
        match blk[0] {
            0x02 => parse_cta(blk, &mut detailed, &mut vics),
            0x70 => parse_displayid(blk, &mut detailed),
            _ => {}
        }
    }

    // Standard timings
    let mut standard: Vec<VideoMode> = Vec::new();
    for k in 0..8 {
        let (b0, b1) = (data[38 + 2 * k], data[39 + 2 * k]);
        if matches!((b0, b1), (0x01, 0x01) | (0x00, 0x00) | (0x20, 0x20)) {
            continue;
        }
        let w = (b0 as u32 + 31) * 8;
        let h = match b1 >> 6 {
            0 if rev >= 3 => w * 10 / 16,
            0 => w,
            1 => w * 3 / 4,
            2 => w * 4 / 5,
            _ => w * 9 / 16,
        };
        standard.push(VideoMode::new(w, h, ((b1 & 0x3F) + 60) as f64, false, "standard"));
    }

    // Established timings
    let established: Vec<VideoMode> = ESTABLISHED
        .iter()
        .filter(|&&(off, bit, ..)| data[off] & (1 << bit) != 0)
        .map(|&(_, _, w, h, hz, il)| VideoMode::new(w, h, hz as f64, il, "established"))
        .collect();

    // Merge: exact timings first so they win over nominal duplicates (74.97 vs 75).
    let mut seen: HashMap<(u32, u32, i64, bool), ()> = HashMap::new();
    let mut modes: Vec<VideoMode> = Vec::new();
    for m in detailed.into_iter().chain(vics).chain(standard).chain(established) {
        if seen.insert((m.width, m.height, m.hz.round() as i64, m.interlaced), ()).is_none() {
            modes.push(m);
        }
    }
    modes.sort_by(|a, b| {
        b.pixels()
            .cmp(&a.pixels())
            .then(b.hz.partial_cmp(&a.hz).unwrap_or(std::cmp::Ordering::Equal))
    });

    // Display parameters (byte 20 = video input definition).
    let input = data[20];
    let digital_input = input & 0x80 != 0;
    let (bit_depth, interface) = if digital_input && rev >= 4 {
        let depth = match (input >> 4) & 0x07 {
            1 => Some(6),
            2 => Some(8),
            3 => Some(10),
            4 => Some(12),
            5 => Some(14),
            6 => Some(16),
            _ => None,
        };
        (depth, interface_name(input & 0x0F).map(str::to_string))
    } else {
        (None, None)
    };
    let (w_cm, h_cm) = (data[21] as u32, data[22] as u32);
    let size_known = w_cm != 0 && h_cm != 0; // zero means undefined / aspect-ratio form
    let gamma = if data[23] == 0xFF { None } else { Some((data[23] as f64 + 100.0) / 100.0) };
    let week = data[16] as u32;
    let manufacture_year = if data[17] >= 1 { Some(data[17] as u32 + 1990) } else { None };
    // Weeks 1-54 are valid; 0 = unspecified, 0xFF = model-year flag.
    let manufacture_week = if (1..=54).contains(&week) { Some(week) } else { None };

    Ok(Edid {
        version: format!("{ver}.{rev}"),
        manufacturer,
        product_code,
        name,
        serial_text,
        serial_number,
        manufacture_year,
        manufacture_week,
        digital_input,
        bit_depth,
        interface,
        width_cm: size_known.then_some(w_cm),
        height_cm: size_known.then_some(h_cm),
        gamma,
        preferred,
        modes,
        limits,
        extension_blocks: ext_count as u32,
        notes,
    })
}
