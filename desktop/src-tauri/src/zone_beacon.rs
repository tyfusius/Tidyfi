//! Live WoW Zone Beacon reader.
//!
//! The WoW Forever `Tidyfi` addon renders a tiny 28-cell binary RGB strip
//! (`112×4` UI pixels, `TOPLEFT` of `UIParent`) encoding the current open-world
//! zone hash, subzone hash, instance ID, and UI map ID immediately on every
//! `PLAYER_ENTERING_WORLD`, `ZONE_CHANGED_NEW_AREA`, `ZONE_CHANGED`, and
//! `ZONE_CHANGED_INDOORS` event.
//!
//! Because every RGB channel is binary (`0` or `255`, decoded with threshold
//! `128`), the signal is immune to gamma, HDR, Night Light, and color profiles,
//! and self-calibrates to any Windows DPI scaling or WoW UI Scale using its
//! 4-cell preamble (Magenta -> Cyan -> Yellow -> Green).

use crate::protocol::{ZoneMatchType, ZoneRule};

pub const CELL_COUNT: usize = 28;
pub const HASH_MOD: u32 = 262_139;
pub const PREAMBLE: [u8; 4] = [5, 3, 6, 2]; // Magenta, Cyan, Yellow, Green

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeaconReading {
    pub zone_hash: u32,
    pub subzone_hash: u32,
    pub instance_id: u32,
    pub ui_map_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeaconPollResult {
    /// Decoded a live beacon reading from the WoW client viewport.
    Reading(BeaconReading),
    /// WoW window is open/visible, but no valid Tidyfi beacon was found yet.
    WindowFoundNoBeacon,
    /// WoW window is not running, hidden, or minimized.
    NoWowWindow,
    /// Platform does not support native Win32 viewport capture.
    Unsupported,
}

/// Cross-language 18-bit polynomial hash (matches `addon/Tidyfi/ZoneBeacon.lua`).
/// Returns `0` for empty strings and `1..=262139` for non-empty strings.
pub fn hash18(value: &str) -> u32 {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return 0;
    }
    let mut h: u32 = 5381;
    for b in normalized.as_bytes() {
        h = (h * 131 + (*b as u32)) % HASH_MOD;
    }
    h + 1
}

/// Quantizes a BGRA pixel (4 bytes: B, G, R, A) into a 3-bit RGB symbol (`0..=7`).
#[inline]
fn bgra_to_symbol(bgra: &[u8]) -> u8 {
    let b = u8::from(bgra[0] >= 128);
    let g = u8::from(bgra[1] >= 128);
    let r = u8::from(bgra[2] >= 128);
    (r << 2) | (g << 1) | b
}

fn read_bits3(cells: &[u8], start: usize, count: usize) -> u32 {
    let mut value: u32 = 0;
    for &c in &cells[start..start + count] {
        value = (value << 3) | (c as u32 & 0x7);
    }
    value
}

fn try_decode_runs<F>(runs: &[(u8, usize, usize)], width: usize, sym_at: &F) -> Option<BeaconReading>
where
    F: Fn(usize) -> u8,
{
    if runs.len() < 4 {
        return None;
    }

    for i in 0..=runs.len() - 4 {
        if runs[i].0 != PREAMBLE[0]
            || runs[i + 1].0 != PREAMBLE[1]
            || runs[i + 2].0 != PREAMBLE[2]
            || runs[i + 3].0 != PREAMBLE[3]
        {
            continue;
        }

        let w0 = runs[i].2;
        let w1 = runs[i + 1].2;
        let w2 = runs[i + 2].2;
        let w3 = runs[i + 3].2;

        // Only the two inner preamble cells (Cyan and Yellow) are guaranteed not to merge
        // with adjacent background pixels (left of cell 0) or payload cells[4] == 2 (Green,
        // e.g. Stormwind City where hash18 >> 15 == 2).
        let min_inner = w1.min(w2);
        let max_inner = w1.max(w2);
        if min_inner < 2 || max_inner > 16 || max_inner > min_inner + 2 {
            continue;
        }

        let mut cell_w = (w1 + w2) as f64 / 2.0;
        if (w0 as f64) < cell_w - 1.5 || (w3 as f64) < cell_w - 1.5 {
            continue;
        }

        // Known exact cell boundary anchors: (cell_index, pixel_x).
        let mut pts: Vec<(f64, f64)> = Vec::with_capacity(CELL_COUNT);
        pts.push((1.0, runs[i + 1].1 as f64));
        pts.push((2.0, runs[i + 2].1 as f64));
        pts.push((3.0, runs[i + 3].1 as f64));
        if ((w0 as f64) - cell_w).abs() <= 1.5 {
            pts.push((0.0, runs[i].1 as f64));
        }

        // Phase-lock (x0, cell_w) incrementally across interior run transitions in cells 3..27
        // so fractional UI-scaled cell widths (e.g. 5.625px at 1080p, 7.5px at 1440p, 11.25px at 4K)
        // never drift across 28 cells.
        let mut cur_cell: usize = 3;
        let mut x0 = runs[i + 1].1 as f64 - cell_w;
        for &( _, run_start, run_w ) in &runs[i + 3..] {
            let n_cells = ((run_w as f64) / cell_w).round().max(1.0) as usize;
            let next_cell = cur_cell + n_cells;
            if next_cell >= CELL_COUNT {
                break;
            }
            let run_end = (run_start + run_w) as f64;
            pts.push((next_cell as f64, run_end));
            cur_cell = next_cell;

            let n = pts.len() as f64;
            let mut sx = 0.0;
            let mut sy = 0.0;
            let mut sxx = 0.0;
            let mut sxy = 0.0;
            for &(px, py) in &pts {
                sx += px;
                sy += py;
                sxx += px * px;
                sxy += px * py;
            }
            let denom = n * sxx - sx * sx;
            if denom > 1e-6 {
                let fit_cw = (n * sxy - sx * sy) / denom;
                let fit_x0 = (sy - fit_cw * sx) / n;
                if (1.8..=17.0).contains(&fit_cw) {
                    cell_w = fit_cw;
                    x0 = fit_x0;
                }
            }
        }

        let first_center = (x0 + 0.5 * cell_w).round();
        let last_center = (x0 + ((CELL_COUNT - 1) as f64 + 0.5) * cell_w).round();
        if first_center < 0.0 || last_center >= width as f64 {
            continue;
        }

        let mut cells = [0u8; CELL_COUNT];
        for (idx, slot) in cells.iter_mut().enumerate() {
            let sample_x = (x0 + (idx as f64 + 0.5) * cell_w)
                .round()
                .clamp(0.0, (width - 1) as f64) as usize;
            *slot = sym_at(sample_x);
        }

        if cells[0..4] != PREAMBLE {
            continue;
        }

        let expected_sum: u32 =
            (17u32 + cells[4..26].iter().map(|&c| c as u32).sum::<u32>()) % 64;
        let got_sum: u32 = ((cells[26] as u32) << 3) | (cells[27] as u32);
        if expected_sum != got_sum {
            continue;
        }

        let zone_hash = read_bits3(&cells, 4, 6);
        let subzone_hash = read_bits3(&cells, 10, 6);
        let instance_id = read_bits3(&cells, 16, 5);
        let ui_map_id = read_bits3(&cells, 21, 5);

        return Some(BeaconReading {
            zone_hash,
            subzone_hash,
            instance_id,
            ui_map_id,
        });
    }

    None
}

/// Decodes a 28-cell beacon from a top-down 32-bit BGRA pixel buffer.
/// Automatically locates the 4-cell preamble (Magenta -> Cyan -> Yellow -> Green),
/// phase-locks fractional cell pixel width across any DPI/UI scale (including when
/// `cells[4] == PREAMBLE[3]` such as Stormwind City), and verifies the 6-bit checksum.
pub fn decode_beacon_from_bgra(
    bgra: &[u8],
    width: usize,
    height: usize,
) -> Option<BeaconReading> {
    if width < CELL_COUNT * 2 || height == 0 || bgra.len() < width * height * 4 {
        return None;
    }

    for y in 0..height {
        let row_offset = y * width * 4;
        let sym_at = |x: usize| -> u8 {
            let off = row_offset + x * 4;
            bgra_to_symbol(&bgra[off..off + 4])
        };

        // Build horizontal run-length segments of quantized 3-bit symbols on this row.
        let mut runs: Vec<(u8, usize, usize)> = Vec::new();
        let mut x = 0;
        while x < width {
            let sym = sym_at(x);
            let start = x;
            while x < width && sym_at(x) == sym {
                x += 1;
            }
            runs.push((sym, start, x - start));
        }

        if let Some(reading) = try_decode_runs(&runs, width, &sym_at) {
            return Some(reading);
        }

        // Fallback: drop 1px anti-aliasing transition seams between cells and retry.
        if runs.iter().any(|r| r.2 == 1) {
            let filtered: Vec<(u8, usize, usize)> =
                runs.into_iter().filter(|r| r.2 >= 2).collect();
            if let Some(reading) = try_decode_runs(&filtered, width, &sym_at) {
                return Some(reading);
            }
        }
    }

    None
}

/// Matches a live beacon reading against saved zone rules with priority:
/// 1. `Instance` matching `instance_id`
/// 2. `Map` matching `ui_map_id`
/// 3. `Subzone` matching `subzone_hash`
/// 4. `Zone` matching `subzone_hash` (so subzones like "The Hushed Bank" saved as Zone Name work and beat parent zone "Duskwood")
/// 5. `Zone` matching `zone_hash`
pub fn match_beacon_rule<'a>(
    reading: &BeaconReading,
    rules: &'a [ZoneRule],
) -> Option<&'a ZoneRule> {
    let active_rules = |mt: ZoneMatchType| {
        rules.iter().filter(move |r| {
            r.enabled && r.match_type == mt && !r.playlist_url.trim().is_empty()
        })
    };

    if reading.instance_id > 0 {
        let id_str = reading.instance_id.to_string();
        if let Some(rule) = active_rules(ZoneMatchType::Instance)
            .find(|r| r.match_value.trim() == id_str)
        {
            return Some(rule);
        }
    }

    if reading.ui_map_id > 0 {
        let map_str = reading.ui_map_id.to_string();
        if let Some(rule) = active_rules(ZoneMatchType::Map)
            .find(|r| r.match_value.trim() == map_str)
        {
            return Some(rule);
        }
    }

    if reading.subzone_hash > 0 {
        if let Some(rule) = active_rules(ZoneMatchType::Subzone)
            .find(|r| hash18(&r.match_value) == reading.subzone_hash)
        {
            return Some(rule);
        }
        if let Some(rule) = active_rules(ZoneMatchType::Zone)
            .find(|r| hash18(&r.match_value) == reading.subzone_hash)
        {
            return Some(rule);
        }
    }

    if reading.zone_hash > 0 {
        if let Some(rule) = active_rules(ZoneMatchType::Zone)
            .find(|r| hash18(&r.match_value) == reading.zone_hash)
        {
            return Some(rule);
        }
    }

    None
}

#[cfg(target_os = "windows")]
mod win32_capture {
    use super::{decode_beacon_from_bgra, BeaconPollResult};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    type HWND = isize;
    type HDC = isize;
    type HBITMAP = isize;
    type HGDIOBJ = isize;

    const SRCCOPY: u32 = 0x00CC_0020;
    const DIB_RGB_COLORS: u32 = 0;
    const BI_RGB: u32 = 0;
    const CAPTURE_WIDTH: i32 = 512;
    const CAPTURE_HEIGHT: i32 = 32;

    #[repr(C)]
    #[derive(Default)]
    struct POINT {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct BITMAPINFOHEADER {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> HWND;
        fn IsWindowVisible(h_wnd: HWND) -> i32;
        fn IsIconic(h_wnd: HWND) -> i32;
        fn ClientToScreen(h_wnd: HWND, lp_point: *mut POINT) -> i32;
        fn GetClientRect(h_wnd: HWND, lp_rect: *mut RECT) -> i32;
        fn GetDC(h_wnd: HWND) -> HDC;
        fn ReleaseDC(h_wnd: HWND, h_dc: HDC) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: HDC) -> HDC;
        fn DeleteDC(hdc: HDC) -> i32;
        fn CreateCompatibleBitmap(hdc: HDC, cx: i32, cy: i32) -> HBITMAP;
        fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
        fn DeleteObject(ho: HGDIOBJ) -> i32;
        fn BitBlt(
            hdc: HDC,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            hdc_src: HDC,
            x1: i32,
            y1: i32,
            rop: u32,
        ) -> i32;
        fn GetDIBits(
            hdc: HDC,
            hbm: HBITMAP,
            start: u32,
            c_lines: u32,
            lpv_bits: *mut u8,
            lpbmi: *mut BITMAPINFOHEADER,
            usage: u32,
        ) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn find_wow_window() -> HWND {
        unsafe {
            let class_name = to_wide("GxWindowClass");
            let hwnd = FindWindowW(class_name.as_ptr(), ptr::null());
            if hwnd != 0 {
                return hwnd;
            }
            let title = to_wide("World of Warcraft");
            FindWindowW(ptr::null(), title.as_ptr())
        }
    }

    pub fn poll() -> BeaconPollResult {
        let hwnd = find_wow_window();
        if hwnd == 0 {
            return BeaconPollResult::NoWowWindow;
        }
        unsafe {
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return BeaconPollResult::NoWowWindow;
            }

            let mut rect = RECT::default();
            if GetClientRect(hwnd, &mut rect) == 0 {
                return BeaconPollResult::WindowFoundNoBeacon;
            }
            let client_w = rect.right - rect.left;
            let client_h = rect.bottom - rect.top;
            if client_w < 120 || client_h < 24 {
                return BeaconPollResult::WindowFoundNoBeacon;
            }

            let mut origin = POINT { x: 0, y: 0 };
            if ClientToScreen(hwnd, &mut origin) == 0 {
                return BeaconPollResult::WindowFoundNoBeacon;
            }

            let cap_w = CAPTURE_WIDTH.min(client_w);
            let cap_h = CAPTURE_HEIGHT.min(client_h);

            let screen_dc = GetDC(0);
            if screen_dc == 0 {
                return BeaconPollResult::WindowFoundNoBeacon;
            }

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc == 0 {
                ReleaseDC(0, screen_dc);
                return BeaconPollResult::WindowFoundNoBeacon;
            }

            let bitmap = CreateCompatibleBitmap(screen_dc, cap_w, cap_h);
            if bitmap == 0 {
                DeleteDC(mem_dc);
                ReleaseDC(0, screen_dc);
                return BeaconPollResult::WindowFoundNoBeacon;
            }

            let old_obj = SelectObject(mem_dc, bitmap);
            let blt_ok = BitBlt(
                mem_dc, 0, 0, cap_w, cap_h, screen_dc, origin.x, origin.y, SRCCOPY,
            );

            let mut buf = vec![0u8; (cap_w as usize) * (cap_h as usize) * 4];
            let mut dib_ok = 0;
            if blt_ok != 0 {
                let mut bmi = BITMAPINFOHEADER {
                    bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    bi_width: cap_w,
                    bi_height: -cap_h, // top-down DIB
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    bi_size_image: 0,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                };
                dib_ok = GetDIBits(
                    mem_dc,
                    bitmap,
                    0,
                    cap_h as u32,
                    buf.as_mut_ptr(),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
            }

            SelectObject(mem_dc, old_obj);
            DeleteObject(bitmap);
            DeleteDC(mem_dc);
            ReleaseDC(0, screen_dc);

            if dib_ok == 0 {
                return BeaconPollResult::WindowFoundNoBeacon;
            }

            match decode_beacon_from_bgra(&buf, cap_w as usize, cap_h as usize) {
                Some(reading) => BeaconPollResult::Reading(reading),
                None => BeaconPollResult::WindowFoundNoBeacon,
            }
        }
    }
}

pub fn poll_wow_beacon() -> BeaconPollResult {
    #[cfg(target_os = "windows")]
    {
        win32_capture::poll()
    }
    #[cfg(not(target_os = "windows"))]
    {
        BeaconPollResult::Unsupported
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_cells_for_test(
        zone: &str,
        subzone: &str,
        instance_id: u32,
        ui_map_id: u32,
    ) -> [u8; CELL_COUNT] {
        let mut cells = [0u8; CELL_COUNT];
        cells[0..4].copy_from_slice(&PREAMBLE);

        let write_bits3 = |arr: &mut [u8], start: usize, count: usize, val: u32| {
            for i in 0..count {
                let shift = (count - 1 - i) * 3;
                arr[start + i] = ((val >> shift) & 0x7) as u8;
            }
        };

        write_bits3(&mut cells, 4, 6, hash18(zone));
        write_bits3(&mut cells, 10, 6, hash18(subzone));
        write_bits3(&mut cells, 16, 5, instance_id.min(32767));
        write_bits3(&mut cells, 21, 5, ui_map_id.min(32767));

        let sum: u32 = (17u32 + cells[4..26].iter().map(|&c| c as u32).sum::<u32>()) % 64;
        cells[26] = ((sum >> 3) & 0x7) as u8;
        cells[27] = (sum & 0x7) as u8;
        cells
    }

    fn render_bgra_strip(
        cells: &[u8; CELL_COUNT],
        cell_px: usize,
        offset_x: usize,
        offset_y: usize,
        width: usize,
        height: usize,
        low_val: u8,
        high_val: u8,
    ) -> Vec<u8> {
        let mut buf = vec![40u8; width * height * 4];
        for (i, &sym) in cells.iter().enumerate() {
            let r = if (sym & 4) != 0 { high_val } else { low_val };
            let g = if (sym & 2) != 0 { high_val } else { low_val };
            let b = if (sym & 1) != 0 { high_val } else { low_val };
            for dy in 0..cell_px {
                let y = offset_y + dy;
                if y >= height {
                    continue;
                }
                for dx in 0..cell_px {
                    let x = offset_x + i * cell_px + dx;
                    if x >= width {
                        continue;
                    }
                    let off = (y * width + x) * 4;
                    buf[off] = b;
                    buf[off + 1] = g;
                    buf[off + 2] = r;
                    buf[off + 3] = 255;
                }
            }
        }
        buf
    }

    #[test]
    fn hash18_matches_cross_language_reference_vectors() {
        assert_eq!(hash18(""), 0);
        assert_eq!(hash18("   "), 0);
        assert_eq!(hash18("Duskwood"), hash18("  duskwood  "));
        assert_eq!(hash18("Duskwood"), 218_468);
        assert_eq!(hash18("The Hushed Bank"), 52_604);
        assert_eq!(hash18("Westfall"), 100_376);
        assert_eq!(hash18("Stormwind City"), 96_721);
        assert_eq!(hash18("Molten Core"), 201_302);
    }

    #[test]
    fn decodes_beacon_across_dpi_scales_offsets_and_gamma_shifts() {
        let cells = encode_cells_for_test("Duskwood", "The Hushed Bank", 0, 1431);

        // Test 100% (4px), 150% (6px), 200% (8px) with gamma-shifted levels (30 vs 220) and Y offset.
        for &(cell_px, off_x, off_y) in &[(4usize, 0usize, 0usize), (6, 2, 3), (8, 4, 2)] {
            let bgra = render_bgra_strip(&cells, cell_px, off_x, off_y, 320, 20, 30, 220);
            let reading = decode_beacon_from_bgra(&bgra, 320, 20)
                .expect("should decode valid beacon strip");
            assert_eq!(reading.zone_hash, hash18("Duskwood"));
            assert_eq!(reading.subzone_hash, hash18("The Hushed Bank"));
            assert_eq!(reading.instance_id, 0);
            assert_eq!(reading.ui_map_id, 1431);
        }
    }

    #[test]
    fn rejects_corrupted_checksum_and_blank_frames() {
        let blank = vec![0u8; 320 * 16 * 4];
        assert!(decode_beacon_from_bgra(&blank, 320, 16).is_none());

        let mut bad_cells = encode_cells_for_test("Westfall", "", 0, 1436);
        bad_cells[27] ^= 1; // corrupt checksum
        let bgra = render_bgra_strip(&bad_cells, 4, 0, 0, 200, 10, 0, 255);
        assert!(decode_beacon_from_bgra(&bgra, 200, 10).is_none());
    }

    #[test]
    fn subzone_saved_as_zone_name_beats_parent_zone() {
        let mk = |mt: ZoneMatchType, mv: &str, pl: &str| ZoneRule {
            id: format!("{}:{mv}", mt.as_str()),
            match_type: mt,
            match_value: mv.to_string(),
            playlist_id: pl.to_string(),
            playlist_name: pl.to_string(),
            playlist_url: format!("https://listen.tidal.com/playlist/{pl}"),
            shuffle: true,
            enabled: true,
        };

        let rules = vec![
            mk(ZoneMatchType::Zone, "Duskwood", "pillow-talk"),
            mk(ZoneMatchType::Zone, "The Hushed Bank", "gago"),
            mk(ZoneMatchType::Zone, "Westfall", "chill-i-brothers"),
        ];

        // Inside Duskwood -> The Hushed Bank: should match "The Hushed Bank" (gago), NOT parent Duskwood!
        let hushed = BeaconReading {
            zone_hash: hash18("Duskwood"),
            subzone_hash: hash18("The Hushed Bank"),
            instance_id: 0,
            ui_map_id: 1431,
        };
        assert_eq!(
            match_beacon_rule(&hushed, &rules).map(|r| r.playlist_id.as_str()),
            Some("gago")
        );

        // Stepping back out to Duskwood -> Raven Hill (no rule for Raven Hill): falls back to Duskwood!
        let duskwood = BeaconReading {
            zone_hash: hash18("Duskwood"),
            subzone_hash: hash18("Raven Hill"),
            instance_id: 0,
            ui_map_id: 1431,
        };
        assert_eq!(
            match_beacon_rule(&duskwood, &rules).map(|r| r.playlist_id.as_str()),
            Some("pillow-talk")
        );

        // Crossing into Westfall -> switches to Westfall!
        let westfall = BeaconReading {
            zone_hash: hash18("Westfall"),
            subzone_hash: hash18("Sentinel Hill"),
            instance_id: 0,
            ui_map_id: 1436,
        };
        assert_eq!(
            match_beacon_rule(&westfall, &rules).map(|r| r.playlist_id.as_str()),
            Some("chill-i-brothers")
        );
    }

    fn render_fractional_bgra_strip(
        cells: &[u8; CELL_COUNT],
        cell_w: f64,
        offset_x: usize,
        left_bg_sym: u8,
        right_bg_sym: u8,
        seam_sym: Option<u8>,
        width: usize,
        height: usize,
    ) -> Vec<u8> {
        let mut buf = vec![0u8; width * height * 4];
        let set_sym = |buf: &mut [u8], x: usize, y: usize, sym: u8| {
            let off = (y * width + x) * 4;
            buf[off] = if (sym & 1) != 0 { 255 } else { 0 };
            buf[off + 1] = if (sym & 2) != 0 { 255 } else { 0 };
            buf[off + 2] = if (sym & 4) != 0 { 255 } else { 0 };
            buf[off + 3] = 255;
        };

        for y in 0..height {
            for x in 0..width {
                let sym = if x < offset_x {
                    left_bg_sym
                } else {
                    let idx = ((x - offset_x) as f64 / cell_w).floor() as usize;
                    if idx < CELL_COUNT {
                        cells[idx]
                    } else {
                        right_bg_sym
                    }
                };
                set_sym(&mut buf, x, y, sym);
            }
            // Optionally inject a 1px anti-aliasing seam between cell 0 and cell 1.
            if let Some(seam) = seam_sym {
                let boundary_x = offset_x + (cell_w.round() as usize);
                if boundary_x < width {
                    set_sym(&mut buf, boundary_x, y, seam);
                }
            }
        }
        buf
    }

    #[test]
    fn decodes_stormwind_city_preamble_collision_and_fractional_resolutions() {
        // Stormwind City hash18 = 96721 -> top 3 bits cells[4] == 2 == PREAMBLE[3] (Green).
        // The old decoder merged PREAMBLE[3] + cells[4] into a 2x run and rejected Stormwind City!
        assert_eq!((hash18("Stormwind City") >> 15) & 7, PREAMBLE[3] as u32);

        let cases = [
            ("Stormwind City", "Trade District", 0u32, 1453u32),
            ("Stormwind City", "", 0, 1453),
            ("Duskwood", "The Hushed Bank", 0, 1431),
            ("Duskwood", "The Dead Acre", 0, 1431),
            ("Elwynn Forest", "Goldshire", 0, 1429),
        ];

        // Real WoW UI-unscaled 4-unit cell widths: 720p, 1080p-win, 1080p, 1200p, 1440p, 1600p, 4K
        let heights = [720.0_f64, 1009.0, 1080.0, 1200.0, 1440.0, 1600.0, 2160.0];

        for &(zone, subzone, inst, map_id) in &cases {
            let cells = encode_cells_for_test(zone, subzone, inst, map_id);
            for &h in &heights {
                let cell_w = 4.0 * h / 768.0;
                // Include left-edge Magenta collision (sym 5) and right-edge same-color background.
                let bgra = render_fractional_bgra_strip(
                    &cells,
                    cell_w,
                    3,
                    PREAMBLE[0],
                    cells[CELL_COUNT - 1],
                    None,
                    512,
                    8,
                );
                let reading = decode_beacon_from_bgra(&bgra, 512, 8).unwrap_or_else(|| {
                    panic!(
                        "failed to decode beacon for {zone}/{subzone} at height={h} (cell_w={cell_w:.3})"
                    )
                });
                assert_eq!(reading.zone_hash, hash18(zone));
                assert_eq!(reading.subzone_hash, hash18(subzone));
                assert_eq!(reading.instance_id, inst);
                assert_eq!(reading.ui_map_id, map_id);
            }
        }

        // Also verify 1px anti-aliasing transition seam between preamble cells still decodes.
        let sw_cells = encode_cells_for_test("Stormwind City", "Cathedral Square", 0, 1453);
        let seam_bgra = render_fractional_bgra_strip(&sw_cells, 7.5, 0, 0, 0, Some(7), 512, 8);
        let seam_reading = decode_beacon_from_bgra(&seam_bgra, 512, 8)
            .expect("should decode Stormwind City even with 1px transition seam");
        assert_eq!(seam_reading.zone_hash, hash18("Stormwind City"));
        assert_eq!(seam_reading.subzone_hash, hash18("Cathedral Square"));
        assert_eq!(seam_reading.ui_map_id, 1453);
    }
}
