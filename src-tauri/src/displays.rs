//! Display enumeration: Win32 (EnumDisplayDevices / EnumDisplaySettings), the
//! CCD API (QueryDisplayConfig) for connection type and exact timings, and the
//! registry for each monitor's raw EDID. Port of the Python `res_checker.py`.

use crate::edid::{self, Edid, VideoMode};
use serde::{Deserialize, Serialize};

/// A mode the UI asks to switch to. `hz` may be an exact EDID rate (74.97) or a
/// nominal one (60 for 59.94); it is matched to the closest driver mode.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeRequest {
    pub width: u32,
    pub height: u32,
    pub hz: f64,
    #[serde(default)]
    pub interlaced: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedMode {
    pub width: u32,
    pub height: u32,
    /// Integer refresh rate the driver was given (dmDisplayFrequency).
    pub hz: u32,
    pub bpp: u32,
    pub interlaced: bool,
    /// Windows reported DISP_CHANGE_RESTART: the change takes effect after a reboot.
    pub restart_required: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    /// Stable id the UI maps to an icon: hdmi, displayport, dvi, vga, internal, wireless, usb, other...
    pub kind: String,
    pub label: String,
    /// Raw DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY value (-1 = not reported).
    pub code: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    pub vsync_num: u32,
    pub vsync_den: u32,
    /// Exact refresh rate (vsync_num / vsync_den).
    pub hz: Option<f64>,
    pub pixel_clock_mhz: f64,
    pub active_w: u32,
    pub active_h: u32,
    pub total_w: u32,
    pub total_h: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverMode {
    pub width: u32,
    pub height: u32,
    pub hz: f64,
    pub bpp: u32,
    pub interlaced: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    /// GDI device name, e.g. `\\.\DISPLAY1` (unique per attached display).
    pub id: String,
    /// Friendly monitor name (EDID name when available).
    pub name: String,
    pub adapter_desc: String,
    pub monitor_desc: String,
    pub is_primary: bool,
    pub connection: Connection,
    pub current: Option<DriverMode>,
    pub timing: Option<Timing>,
    pub driver_modes: Vec<DriverMode>,
    pub edid: Option<Edid>,
    pub edid_error: String,
    /// Raw EDID bytes as lowercase hex (for the hex viewer).
    pub edid_hex: Option<String>,
    /// Convenience copy of `edid.modes` kept next to the driver modes.
    pub edid_modes: Vec<VideoMode>,
}

/// Map DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY to (kind, label).
fn connection_from_code(code: i64) -> Connection {
    let (kind, label) = match code {
        0 => ("vga", "VGA"),
        1 => ("analog", "S-Video"),
        2 => ("analog", "Composite"),
        3 => ("analog", "Component"),
        4 => ("dvi", "DVI"),
        5 => ("hdmi", "HDMI"),
        6 => ("internal", "LVDS (內建面板)"),
        8 => ("other", "D-JPN"),
        9 => ("other", "SDI"),
        10 => ("displayport", "DisplayPort"),
        11 => ("internal", "DisplayPort (eDP 內建面板)"),
        12 => ("other", "UDI"),
        13 => ("internal", "UDI (內建面板)"),
        14 => ("other", "SDTV Dongle"),
        15 => ("wireless", "Miracast (無線)"),
        16 => ("indirect", "Indirect (有線)"),
        17 => ("indirect", "Indirect (虛擬)"),
        18 => ("usb", "DisplayPort over USB"),
        0x8000_0000 => ("internal", "內建面板"),
        _ => ("other", "未知"),
    };
    Connection { kind: kind.to_string(), label: label.to_string(), code }
}

#[cfg(windows)]
pub fn enumerate() -> Result<Vec<DisplayInfo>, String> {
    win::enumerate()
}

#[cfg(not(windows))]
pub fn enumerate() -> Result<Vec<DisplayInfo>, String> {
    Err("Res Checker only supports Windows.".to_string())
}

/// Switch display `id` (`\\.\DISPLAY1`) to `req`. With `persist == false` the
/// change is dynamic only (lost on reboot / sign-out), which is what the UI uses
/// while the "keep these settings?" countdown runs; `persist == true` also
/// writes the mode to the registry.
#[cfg(windows)]
pub fn set_mode(id: &str, req: &ModeRequest, persist: bool) -> Result<AppliedMode, String> {
    win::set_mode(id, req, persist)
}

#[cfg(not(windows))]
pub fn set_mode(_id: &str, _req: &ModeRequest, _persist: bool) -> Result<AppliedMode, String> {
    Err("Res Checker only supports Windows.".to_string())
}

/// Pick the driver mode that best matches a requested resolution / refresh rate.
/// Same size and scan type, refresh within 1 Hz (the driver only knows integer
/// rates: 59.94 -> 59 or 60), then prefer the current colour depth.
fn closest_driver_mode<'a>(modes: &'a [DriverMode], req: &ModeRequest, cur_bpp: u32) -> Option<&'a DriverMode> {
    modes
        .iter()
        .filter(|m| m.width == req.width && m.height == req.height && m.interlaced == req.interlaced)
        .filter(|m| (m.hz - req.hz).abs() <= 1.0)
        .min_by(|a, b| {
            let da = (a.hz - req.hz).abs();
            let db = (b.hz - req.hz).abs();
            da.partial_cmp(&db)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then((a.bpp != cur_bpp).cmp(&(b.bpp != cur_bpp)))
                .then(b.bpp.cmp(&a.bpp))
        })
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::collections::{BTreeSet, HashMap};
    use std::mem::{size_of, zeroed};
    use windows::core::PCWSTR;
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Foundation::{ERROR_SUCCESS, LUID};
    use windows::Win32::Graphics::Gdi::*;
    use winreg::enums::{RegType, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    const DM_INTERLACED: u32 = 0x0000_0002;
    const PATH_MODE_IDX_INVALID: u32 = 0xFFFF_FFFF;

    /// Everything the CCD query tells us about one active display path.
    struct PathInfo {
        timing: Timing,
        friendly_name: String,
        monitor_path: String,
        output_tech: i64,
    }

    /// NUL-terminated UTF-16 buffer -> String.
    fn wstr(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn enum_settings(device: &[u16], index: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DriverMode> {
        unsafe {
            let mut dm: DEVMODEW = zeroed();
            dm.dmSize = size_of::<DEVMODEW>() as u16;
            if !EnumDisplaySettingsExW(PCWSTR(device.as_ptr()), index, &mut dm, EDS_RAWMODE).as_bool() {
                return None;
            }
            Some(DriverMode {
                width: dm.dmPelsWidth,
                height: dm.dmPelsHeight,
                hz: dm.dmDisplayFrequency as f64,
                bpp: dm.dmBitsPerPel,
                interlaced: dm.Anonymous2.dmDisplayFlags & DM_INTERLACED != 0,
            })
        }
    }

    /// All unique modes the driver reports for this output, best first.
    fn list_modes(device: &[u16]) -> Vec<DriverMode> {
        let mut set: BTreeSet<(u64, u32, u32, u32, u32, bool)> = BTreeSet::new();
        let mut i = 0u32;
        while let Some(m) = enum_settings(device, ENUM_DISPLAY_SETTINGS_MODE(i)) {
            // Skip bogus 0/1 Hz entries some drivers report.
            if m.width > 0 && m.height > 0 && m.hz > 1.0 {
                set.insert((m.width as u64 * m.height as u64, m.width, m.height, m.hz as u32, m.bpp, m.interlaced));
            }
            i += 1;
        }
        set.into_iter()
            .rev()
            .map(|(_, width, height, hz, bpp, interlaced)| DriverMode {
                width,
                height,
                hz: hz as f64,
                bpp,
                interlaced,
            })
            .collect()
    }

    fn monitor_description(adapter: &[u16]) -> String {
        unsafe {
            let mut dd: DISPLAY_DEVICEW = zeroed();
            dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(PCWSTR(adapter.as_ptr()), 0, &mut dd, 0).as_bool() {
                wstr(&dd.DeviceString)
            } else {
                String::new()
            }
        }
    }

    /// CCD: exact refresh rate, signal timing, connection type and monitor path
    /// for every active path, keyed by GDI device name (`\\.\DISPLAY1`).
    fn query_paths() -> HashMap<String, PathInfo> {
        let mut result = HashMap::new();
        unsafe {
            let (mut num_paths, mut num_modes) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes) != ERROR_SUCCESS {
                return result;
            }
            let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![zeroed(); num_paths as usize];
            let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![zeroed(); num_modes as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut num_paths,
                paths.as_mut_ptr(),
                &mut num_modes,
                modes.as_mut_ptr(),
                None,
            ) != ERROR_SUCCESS
            {
                return result;
            }

            for path in paths.iter().take(num_paths as usize) {
                let (src, tgt) = (&path.sourceInfo, &path.targetInfo);

                // Map the path's source back to a GDI device name so it can be
                // joined with the EnumDisplayDevices results.
                let mut src_name: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
                src_name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                src_name.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
                src_name.header.adapterId = LUID { LowPart: src.adapterId.LowPart, HighPart: src.adapterId.HighPart };
                src_name.header.id = src.id;
                if DisplayConfigGetDeviceInfo(&mut src_name.header) != ERROR_SUCCESS.0 as i32 {
                    continue;
                }
                let gdi_name = wstr(&src_name.viewGdiDeviceName);

                // EDID friendly name + device path of the monitor on this target.
                let mut tgt_name: DISPLAYCONFIG_TARGET_DEVICE_NAME = zeroed();
                tgt_name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                tgt_name.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
                tgt_name.header.adapterId = tgt.adapterId;
                tgt_name.header.id = tgt.id;
                let (mut friendly, mut monitor_path) = (String::new(), String::new());
                let mut output_tech = tgt.outputTechnology.0 as i64;
                if DisplayConfigGetDeviceInfo(&mut tgt_name.header) == ERROR_SUCCESS.0 as i32 {
                    friendly = wstr(&tgt_name.monitorFriendlyDeviceName);
                    monitor_path = wstr(&tgt_name.monitorDevicePath);
                    output_tech = tgt_name.outputTechnology.0 as i64;
                }

                // Prefer the full video-signal info from the target mode entry;
                // fall back to the path's own refreshRate rational.
                let (mut vs_num, mut vs_den) = (tgt.refreshRate.Numerator, tgt.refreshRate.Denominator);
                let (mut pixel_rate, mut aw, mut ah, mut tw, mut th) = (0u64, 0u32, 0u32, 0u32, 0u32);
                let idx = tgt.Anonymous.modeInfoIdx;
                if idx != PATH_MODE_IDX_INVALID && idx < num_modes {
                    let mi = &modes[idx as usize];
                    if mi.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET {
                        let sig = &mi.Anonymous.targetMode.targetVideoSignalInfo;
                        if sig.vSyncFreq.Denominator != 0 {
                            vs_num = sig.vSyncFreq.Numerator;
                            vs_den = sig.vSyncFreq.Denominator;
                        }
                        pixel_rate = sig.pixelRate;
                        aw = sig.activeSize.cx;
                        ah = sig.activeSize.cy;
                        tw = sig.totalSize.cx;
                        th = sig.totalSize.cy;
                    }
                }

                result.insert(
                    gdi_name,
                    PathInfo {
                        timing: Timing {
                            vsync_num: vs_num,
                            vsync_den: vs_den,
                            hz: if vs_den != 0 { Some(vs_num as f64 / vs_den as f64) } else { None },
                            pixel_clock_mhz: pixel_rate as f64 / 1e6,
                            active_w: aw,
                            active_h: ah,
                            total_w: tw,
                            total_h: th,
                        },
                        friendly_name: friendly,
                        monitor_path,
                        output_tech,
                    },
                );
            }
        }
        result
    }

    /// Fetch a monitor's raw EDID from the registry, given its CCD device path
    /// (`\\?\DISPLAY#AUS2756#5&1a2b3c4d&0&UID4352#{guid}`).
    fn read_edid(monitor_path: &str) -> Option<Vec<u8>> {
        let trimmed = monitor_path.trim_start_matches(['\\', '?']);
        let parts: Vec<&str> = trimmed.split('#').collect();
        if parts.len() < 3 || !parts[0].eq_ignore_ascii_case("DISPLAY") {
            return None;
        }
        let key = format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{}\{}\Device Parameters", parts[1], parts[2]);
        let k = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(key).ok()?;
        let v = k.get_raw_value("EDID").ok()?;
        (v.vtype == RegType::REG_BINARY).then(|| v.bytes)
    }

    fn disp_change_message(code: i32) -> String {
        match code {
            -1 => "顯示卡驅動無法套用此模式 (DISP_CHANGE_FAILED)".to_string(),
            -2 => "不支援此顯示模式 (DISP_CHANGE_BADMODE)".to_string(),
            -3 => "無法寫入登錄檔 (DISP_CHANGE_NOTUPDATED)".to_string(),
            -4 => "參數旗標無效 (DISP_CHANGE_BADFLAGS)".to_string(),
            -5 => "參數無效 (DISP_CHANGE_BADPARAM)".to_string(),
            -6 => "此系統支援 DualView，無法變更 (DISP_CHANGE_BADDUALVIEW)".to_string(),
            other => format!("變更顯示設定失敗 (code {other})"),
        }
    }

    pub fn set_mode(id: &str, req: &ModeRequest, persist: bool) -> Result<AppliedMode, String> {
        let dev = to_wide(id);
        let current = enum_settings(&dev, ENUM_CURRENT_SETTINGS).ok_or("無法讀取目前的顯示設定")?;
        let modes = list_modes(&dev);
        let target = closest_driver_mode(&modes, req, current.bpp).ok_or_else(|| {
            format!(
                "顯示卡驅動未提供 {}×{} @ {} Hz，無法套用（可能受驅動 / 線材 / 連結頻寬限制）",
                req.width,
                req.height,
                (req.hz * 100.0).round() / 100.0
            )
        })?;

        unsafe {
            // Start from the current settings so position / orientation are kept.
            let mut dm: DEVMODEW = zeroed();
            dm.dmSize = size_of::<DEVMODEW>() as u16;
            if !EnumDisplaySettingsExW(PCWSTR(dev.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm, EDS_RAWMODE).as_bool() {
                return Err("無法讀取目前的顯示設定".to_string());
            }
            dm.dmPelsWidth = target.width;
            dm.dmPelsHeight = target.height;
            dm.dmDisplayFrequency = target.hz as u32;
            dm.dmBitsPerPel = target.bpp;
            let flags = dm.Anonymous2.dmDisplayFlags;
            dm.Anonymous2.dmDisplayFlags = if target.interlaced { flags | DM_INTERLACED } else { flags & !DM_INTERLACED };
            dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_BITSPERPEL | DM_DISPLAYFLAGS;

            let test = ChangeDisplaySettingsExW(PCWSTR(dev.as_ptr()), Some(&dm), None, CDS_TEST, None);
            if test != DISP_CHANGE_SUCCESSFUL {
                return Err(disp_change_message(test.0));
            }
            let flags = if persist { CDS_UPDATEREGISTRY } else { CDS_TYPE(0) };
            let rc = ChangeDisplaySettingsExW(PCWSTR(dev.as_ptr()), Some(&dm), None, flags, None);
            if rc != DISP_CHANGE_SUCCESSFUL && rc != DISP_CHANGE_RESTART {
                return Err(disp_change_message(rc.0));
            }
            Ok(AppliedMode {
                width: target.width,
                height: target.height,
                hz: target.hz as u32,
                bpp: target.bpp,
                interlaced: target.interlaced,
                restart_required: rc == DISP_CHANGE_RESTART,
            })
        }
    }

    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn enumerate() -> Result<Vec<DisplayInfo>, String> {
        let paths = query_paths();
        let mut out = Vec::new();
        let mut i = 0u32;
        loop {
            let mut dd: DISPLAY_DEVICEW = unsafe { zeroed() };
            dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut dd, 0) }.as_bool() {
                break;
            }
            i += 1;
            if dd.StateFlags.0 & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP.0 == 0 {
                continue;
            }
            let id = wstr(&dd.DeviceName);
            let dev = to_wide(&id);
            let path = paths.get(&id);

            let monitor_desc = monitor_description(&dev);
            let (edid, edid_error, edid_hex) = match path {
                None => (None, "monitor device path unavailable (CCD query failed)".to_string(), None),
                Some(p) => match read_edid(&p.monitor_path) {
                    None => (None, "EDID not found in the registry".to_string(), None),
                    Some(raw) => match edid::parse_edid(&raw) {
                        Ok(e) => (Some(e), String::new(), Some(to_hex(&raw))),
                        Err(msg) => (None, msg, Some(to_hex(&raw))),
                    },
                },
            };

            let name = [
                path.map(|p| p.friendly_name.clone()).unwrap_or_default(),
                edid.as_ref().map(|e| e.name.clone()).unwrap_or_default(),
                monitor_desc.clone(),
            ]
            .into_iter()
            .find(|s| !s.trim().is_empty())
            .unwrap_or_else(|| id.clone());

            let edid_modes = edid.as_ref().map(|e| e.modes.clone()).unwrap_or_default();
            out.push(DisplayInfo {
                id,
                name,
                adapter_desc: wstr(&dd.DeviceString),
                monitor_desc,
                is_primary: dd.StateFlags.0 & DISPLAY_DEVICE_PRIMARY_DEVICE.0 != 0,
                connection: connection_from_code(path.map(|p| p.output_tech).unwrap_or(-1)),
                current: enum_settings(&dev, ENUM_CURRENT_SETTINGS),
                timing: path.map(|p| p.timing.clone()),
                driver_modes: list_modes(&dev),
                edid,
                edid_error,
                edid_hex,
                edid_modes,
            });
        }
        Ok(out)
    }
}

#[cfg(all(test, windows))]
mod tests {
    /// Smoke test against the real machine: enumeration must succeed, and every
    /// parsed EDID must expose at least one mode. Run with `--nocapture` to dump the JSON.
    #[test]
    fn enumerate_real_displays() {
        let displays = super::enumerate().expect("enumeration failed");
        println!("{}", serde_json::to_string_pretty(&displays).unwrap());
        for d in &displays {
            if let Some(e) = &d.edid {
                assert!(!e.modes.is_empty(), "{} has an EDID without modes", d.name);
            }
        }
    }
}

#[cfg(test)]
mod match_tests {
    use super::{closest_driver_mode, DriverMode, ModeRequest};

    fn dm(width: u32, height: u32, hz: f64, bpp: u32) -> DriverMode {
        DriverMode { width, height, hz, bpp, interlaced: false }
    }

    fn req(width: u32, height: u32, hz: f64) -> ModeRequest {
        ModeRequest { width, height, hz, interlaced: false }
    }

    #[test]
    fn exact_edid_rate_maps_to_integer_driver_rate() {
        let modes = [dm(1920, 1080, 75.0, 32), dm(1920, 1080, 60.0, 32), dm(1920, 1080, 59.0, 32)];
        assert_eq!(closest_driver_mode(&modes, &req(1920, 1080, 74.97), 32).unwrap().hz, 75.0);
        assert_eq!(closest_driver_mode(&modes, &req(1920, 1080, 59.94), 32).unwrap().hz, 60.0);
    }

    #[test]
    fn prefers_current_colour_depth() {
        let modes = [dm(1280, 720, 60.0, 16), dm(1280, 720, 60.0, 32), dm(1280, 720, 60.0, 8)];
        assert_eq!(closest_driver_mode(&modes, &req(1280, 720, 60.0), 32).unwrap().bpp, 32);
    }

    #[test]
    fn rejects_modes_the_driver_does_not_offer() {
        let modes = [dm(1920, 1080, 60.0, 32)];
        assert!(closest_driver_mode(&modes, &req(1920, 1080, 144.0), 32).is_none());
        assert!(closest_driver_mode(&modes, &req(2560, 1440, 60.0), 32).is_none());
    }
}
