//! Minimalist matte per-pixel-alpha renderer for Cronista's floating dictation bar
//! (`UpdateLayeredWindow` + `WS_EX_LAYERED`).
//!
//! Generous, legible, and universally intuitive (classic Microphone icon -> Stop square
//! + live monochrome waveform -> Checkmark), built strictly in Cronista's calm flat matte
//! `#111216` studio palette with a whisper-thin `1px` neutral hairline border.

#[cfg(windows)]
pub mod render {
    use crate::engine::dictation::HudPhase;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
        GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
        ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
        CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER,
        DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_SWISS,
        OUT_DEFAULT_PRECIS, TRANSPARENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

    /// Shadow padding around the bar so the grounded drop shadow fades out seamlessly.
    pub const SHADOW_PAD: i32 = 16;
    pub const PILL_IDLE_W: i32 = 356;
    pub const PILL_IDLE_H: i32 = 54;
    pub const PILL_ACTIVE_W: i32 = 508;
    pub const PILL_ACTIVE_H: i32 = 66;

    pub const SURF_IDLE_W: i32 = PILL_IDLE_W + SHADOW_PAD * 2;
    pub const SURF_IDLE_H: i32 = PILL_IDLE_H + SHADOW_PAD * 2;
    pub const SURF_ACTIVE_W: i32 = PILL_ACTIVE_W + SHADOW_PAD * 2;
    pub const SURF_ACTIVE_H: i32 = PILL_ACTIVE_H + SHADOW_PAD * 2;

    // Cronista native dark palette (from src/ui/theme.rs)
    const SURFACE: (f32, f32, f32) = (0x11 as f32 / 255.0, 0x12 as f32 / 255.0, 0x16 as f32 / 255.0);
    const SURFACE_HOV: (f32, f32, f32) = (0x15 as f32 / 255.0, 0x16 as f32 / 255.0, 0x1B as f32 / 255.0);
    const BTN_BG: (f32, f32, f32) = (0x1C as f32 / 255.0, 0x1E as f32 / 255.0, 0x26 as f32 / 255.0);
    const CHIP_BG: (f32, f32, f32) = (0x18 as f32 / 255.0, 0x19 as f32 / 255.0, 0x20 as f32 / 255.0);
    const ICON_HOV_BG: (f32, f32, f32) = (0x21 as f32 / 255.0, 0x23 as f32 / 255.0, 0x2B as f32 / 255.0);
    const TEXT_PRIMARY: (f32, f32, f32) = (0xEC as f32 / 255.0, 0xEC as f32 / 255.0, 0xEF as f32 / 255.0);
    const TEXT_MUTED: (f32, f32, f32) = (0x96 as f32 / 255.0, 0x98 as f32 / 255.0, 0xA2 as f32 / 255.0);
    const TEXT_DIM: (f32, f32, f32) = (0x72 as f32 / 255.0, 0x74 as f32 / 255.0, 0x7E as f32 / 255.0);
    const ACCENT: (f32, f32, f32) = (1.0, 0x5A as f32 / 255.0, 0x4E as f32 / 255.0);
    const OK_GREEN: (f32, f32, f32) = (0x3D as f32 / 255.0, 0xDC as f32 / 255.0, 0x97 as f32 / 255.0);
    const OK_BG: (f32, f32, f32) = (0x15 as f32 / 255.0, 0x28 as f32 / 255.0, 0x20 as f32 / 255.0);
    const WARN_AMBER: (f32, f32, f32) = (0xF5 as f32 / 255.0, 0xB7 as f32 / 255.0, 0x4F as f32 / 255.0);

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum HoverZone {
        #[default]
        None,
        Body,
        OpenApp,
        CloseOrCancel,
    }

    pub struct HudRenderInput<'a> {
        pub phase: &'a HudPhase,
        pub preview: &'a str,
        pub level: f32,
        pub bars: [f32; 7],
        pub tick: u32,
        pub hotkey_label: &'a str,
        pub lang_es: bool,
        pub push_to_talk: bool,
        pub hover: HoverZone,
    }

    pub fn surface_size(compact: bool) -> (i32, i32) {
        if compact {
            (SURF_IDLE_W, SURF_IDLE_H)
        } else {
            (SURF_ACTIVE_W, SURF_ACTIVE_H)
        }
    }

    /// Hit-test a surface-local cursor coordinate `(lx, ly)` against the bar & controls.
    pub fn hit_test(lx: i32, ly: i32, compact: bool, phase: &HudPhase) -> HoverZone {
        let (sw, sh) = surface_size(compact);
        let pad = SHADOW_PAD;
        let pw = sw - pad * 2;
        let ph = sh - pad * 2;
        let px = lx - pad;
        let py = ly - pad;
        if px < 0 || py < 0 || px > pw || py > ph {
            return HoverZone::None;
        }
        if compact {
            let cy = ph / 2;
            let close_cx = pw - 23;
            let open_cx = pw - 56;
            if (px - close_cx).abs() <= 14 && (py - cy).abs() <= 16 {
                return HoverZone::CloseOrCancel;
            }
            if (px - open_cx).abs() <= 14 && (py - cy).abs() <= 16 {
                return HoverZone::OpenApp;
            }
            HoverZone::Body
        } else if matches!(phase, HudPhase::Listening | HudPhase::LoadingModel) {
            let cy = ph / 2;
            let close_cx = pw - 25;
            if (px - close_cx).abs() <= 15 && (py - cy).abs() <= 16 {
                return HoverZone::CloseOrCancel;
            }
            HoverZone::Body
        } else {
            HoverZone::Body
        }
    }

    struct Canvas {
        w: usize,
        h: usize,
        /// Premultiplied BGRA bytes (length = w * h * 4).
        px: Vec<u8>,
    }

    impl Canvas {
        fn new(w: i32, h: i32) -> Self {
            let wu = w as usize;
            let hu = h as usize;
            Self {
                w: wu,
                h: hu,
                px: vec![0u8; wu * hu * 4],
            }
        }

        #[inline]
        fn blend_pixel(&mut self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
            if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || a <= 0.001 {
                return;
            }
            let a = a.clamp(0.0, 1.0);
            let idx = (y as usize * self.w + x as usize) * 4;
            let inv = 1.0 - a;
            let db = self.px[idx] as f32 / 255.0;
            let dg = self.px[idx + 1] as f32 / 255.0;
            let dr = self.px[idx + 2] as f32 / 255.0;
            let da = self.px[idx + 3] as f32 / 255.0;

            let out_b = b * a + db * inv;
            let out_g = g * a + dg * inv;
            let out_r = r * a + dr * inv;
            let out_a = a + da * inv;

            self.px[idx] = (out_b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            self.px[idx + 1] = (out_g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            self.px[idx + 2] = (out_r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            self.px[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }

        #[inline]
        fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, rad: f32) -> f32 {
            let qx = (px - cx).abs() - (hx - rad);
            let qy = (py - cy).abs() - (hy - rad);
            let ox = qx.max(0.0);
            let oy = qy.max(0.0);
            (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad
        }

        #[allow(clippy::too_many_arguments)]
        fn fill_shadow(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            rad: f32,
            blur: f32,
            offset_y: f32,
            max_alpha: f32,
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5 + offset_y;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - blur - 1.0).floor() as i32).max(0);
            let max_x = ((x1 + blur + 1.0).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 + offset_y - blur - 1.0).floor() as i32).max(0);
            let max_y = ((y1 + offset_y + blur + 1.0).ceil() as i32).min(self.h as i32 - 1);

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_round_rect(fx, fy, cx, cy, hx, hy, rad);
                    if d < blur {
                        let t = (1.0 - (d.max(0.0) / blur)).clamp(0.0, 1.0);
                        let a = t * t * t * max_alpha;
                        self.blend_pixel(x, y, 0.0, 0.0, 0.0, a);
                    }
                }
            }
        }

        fn fill_round_rect(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            rad: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - 1.5).floor() as i32).max(0);
            let max_x = ((x1 + 1.5).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 - 1.5).floor() as i32).max(0);
            let max_y = ((y1 + 1.5).ceil() as i32).min(self.h as i32 - 1);

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_round_rect(fx, fy, cx, cy, hx, hy, rad);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn stroke_round_rect(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            rad: f32,
            thickness: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - 1.5).floor() as i32).max(0);
            let max_x = ((x1 + 1.5).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 - 1.5).floor() as i32).max(0);
            let max_y = ((y1 + 1.5).ceil() as i32).min(self.h as i32 - 1);
            let half_t = thickness * 0.5;

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_round_rect(fx, fy, cx, cy, hx, hy, rad);
                    let sd = (d + half_t).abs() - half_t;
                    let cov = (0.5 - sd).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        fn fill_disc(&mut self, cx: f32, cy: f32, rad: f32, rgba: (f32, f32, f32, f32)) {
            let min_x = ((cx - rad - 1.5).floor() as i32).max(0);
            let max_x = ((cx + rad + 1.5).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((cy - rad - 1.5).floor() as i32).max(0);
            let max_y = ((cy + rad + 1.5).ceil() as i32).min(self.h as i32 - 1);
            for y in min_y..=max_y {
                let dy = y as f32 + 0.5 - cy;
                for x in min_x..=max_x {
                    let dx = x as f32 + 0.5 - cx;
                    let cov = (rad + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        /// Draws a crisp anti-aliased semicircular bottom U-arc centered at `(cx, cy)`.
        fn stroke_bottom_arc(
            &mut self,
            cx: f32,
            cy: f32,
            rad: f32,
            half_w: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let min_x = ((cx - rad - half_w - 2.0).floor() as i32).max(0);
            let max_x = ((cx + rad + half_w + 2.0).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((cy - half_w - 2.0).floor() as i32).max(0);
            let max_y = ((cy + rad + half_w + 2.0).ceil() as i32).min(self.h as i32 - 1);
            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                let dy = py - cy;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let dx = px - cx;
                    let d = if dy >= 0.0 {
                        ((dx * dx + dy * dy).sqrt() - rad).abs() - half_w
                    } else {
                        // Round endcaps at (-rad, 0) and (+rad, 0)
                        let d_l = ((dx + rad).powi(2) + dy * dy).sqrt() - half_w;
                        let d_r = ((dx - rad).powi(2) + dy * dy).sqrt() - half_w;
                        d_l.min(d_r)
                    };
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn stroke_segment(
            &mut self,
            ax: f32,
            ay: f32,
            bx: f32,
            by: f32,
            half_w: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let min_x = (ax.min(bx) - half_w - 1.5).floor().max(0.0) as i32;
            let max_x = (ax.max(bx) + half_w + 1.5).ceil().min(self.w as f32 - 1.0) as i32;
            let min_y = (ay.min(by) - half_w - 1.5).floor().max(0.0) as i32;
            let max_y = (ay.max(by) + half_w + 1.5).ceil().min(self.h as f32 - 1.0) as i32;
            let vx = bx - ax;
            let vy = by - ay;
            let len_sq = (vx * vx + vy * vy).max(1e-6);

            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let t = (((px - ax) * vx + (py - ay) * vy) / len_sq).clamp(0.0, 1.0);
                    let dx = px - (ax + vx * t);
                    let dy = py - (ay + vy * t);
                    let cov = (0.5 - ((dx * dx + dy * dy).sqrt() - half_w)).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        /// Draws a razor-sharp, universal anti-aliased Microphone icon centered at `(cx, cy)`.
        fn draw_mic_icon(&mut self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
            // Mic capsule head
            self.fill_round_rect(cx - 3.2, cy - 8.5, cx + 3.2, cy + 1.2, 3.2, rgba);
            // U-cradle arc around bottom of capsule
            self.stroke_bottom_arc(cx, cy - 1.2, 6.0, 0.80, rgba);
            // Vertical stem
            self.stroke_segment(cx, cy + 4.8, cx, cy + 8.4, 0.80, rgba);
            // Flat base bar
            self.stroke_segment(cx - 3.8, cy + 8.4, cx + 3.8, cy + 8.4, 0.80, rgba);
        }
    }

    fn wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_aa_text(
        canvas: &mut Canvas,
        rect: RECT,
        text: &str,
        font_px: i32,
        weight: i32,
        rgb: (f32, f32, f32),
        alpha: f32,
        centered: bool,
    ) {
        let tw = (rect.right - rect.left).max(1);
        let th = (rect.bottom - rect.top).max(1);
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: tw,
                biHeight: -th,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return;
        };
        if bits.is_null() {
            let _ = DeleteObject(dib);
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return;
        }
        let old_bmp = SelectObject(mem_dc, dib);

        let byte_len = (tw as usize) * (th as usize) * 4;
        ptr::write_bytes(bits as *mut u8, 0, byte_len);

        let face = wide_null("Segoe UI");
        let font = CreateFontW(
            -font_px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            ANTIALIASED_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            PCWSTR(face.as_ptr()),
        );
        let old_font = SelectObject(mem_dc, font);
        SetBkMode(mem_dc, TRANSPARENT);
        SetTextColor(mem_dc, COLORREF(0x00FFFFFF));

        let mut local_r = RECT {
            left: 0,
            top: 0,
            right: tw,
            bottom: th,
        };
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let flags = if centered {
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX
        } else {
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX
        };
        DrawTextW(mem_dc, &mut wide, &mut local_r, flags);

        let src = std::slice::from_raw_parts(bits as *const u8, byte_len);
        for y in 0..th {
            let row = y as usize * tw as usize * 4;
            for x in 0..tw {
                let cov = src[row + x as usize * 4 + 2];
                if cov > 0 {
                    let a = (cov as f32 / 255.0).powf(0.88) * alpha;
                    canvas.blend_pixel(rect.left + x, rect.top + y, rgb.0, rgb.1, rgb.2, a);
                }
            }
        }

        SelectObject(mem_dc, old_font);
        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(font);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }

    pub unsafe fn update_layered_hud(hwnd: HWND, pos: Option<(i32, i32)>, inp: &HudRenderInput<'_>) {
        let compact = matches!(inp.phase, HudPhase::Idle);
        let (sw, sh) = surface_size(compact);
        let pad = SHADOW_PAD as f32;
        let x0 = pad;
        let y0 = pad;
        let x1 = (sw - SHADOW_PAD) as f32;
        let y1 = (sh - SHADOW_PAD) as f32;
        let cy = (y0 + y1) * 0.5;
        let rad = if compact { 14.0 } else { 15.0 };

        let mut canvas = Canvas::new(sw, sh);

        // 1. Quiet grounded shadow
        canvas.fill_shadow(x0, y0, x1, y1, rad, 13.0, 5.0, 0.44);

        // 2. Flat matte obsidian surface (#111216)
        let body_hover = inp.hover == HoverZone::Body;
        let surf = if compact && body_hover {
            SURFACE_HOV
        } else {
            SURFACE
        };
        canvas.fill_round_rect(x0, y0, x1, y1, rad, (surf.0, surf.1, surf.2, 0.98));

        // 3. Crisp 1px neutral hairline border
        let border_a = if body_hover { 0.16 } else { 0.10 };
        canvas.stroke_round_rect(x0, y0, x1, y1, rad, 1.0, (1.0, 1.0, 1.0, border_a));

        if compact {
            // Left: generous 36x36 tactile Microphone button (universally intuitive!)
            let mic_cx = x0 + 27.0;
            let mic_bg = if body_hover { ACCENT } else { BTN_BG };
            canvas.fill_round_rect(
                mic_cx - 18.0,
                cy - 18.0,
                mic_cx + 18.0,
                cy + 18.0,
                10.0,
                (mic_bg.0, mic_bg.1, mic_bg.2, 1.0),
            );
            if !body_hover {
                canvas.stroke_round_rect(
                    mic_cx - 18.0,
                    cy - 18.0,
                    mic_cx + 18.0,
                    cy + 18.0,
                    10.0,
                    1.0,
                    (1.0, 1.0, 1.0, 0.08),
                );
            }
            let mic_fg = if body_hover {
                (1.0, 1.0, 1.0, 1.0)
            } else {
                (TEXT_PRIMARY.0, TEXT_PRIMARY.1, TEXT_PRIMARY.2, 0.95)
            };
            canvas.draw_mic_icon(mic_cx, cy, mic_fg);

            // Crisp label ("Dictar" / "Dictate")
            let lbl = if inp.lang_es { "Dictar" } else { "Dictate" };
            draw_aa_text(
                &mut canvas,
                RECT {
                    left: (x0 + 56.0) as i32,
                    top: y0 as i32,
                    right: (x0 + 122.0) as i32,
                    bottom: y1 as i32,
                },
                lbl,
                15,
                600,
                TEXT_PRIMARY,
                1.0,
                false,
            );

            // Clean recessed keycap chip for hotkey
            let hk_x0 = x0 + 120.0;
            let hk_x1 = x1 - 80.0;
            let hk_y0 = y0 + 13.0;
            let hk_y1 = y1 - 13.0;
            canvas.fill_round_rect(
                hk_x0,
                hk_y0,
                hk_x1,
                hk_y1,
                7.0,
                (CHIP_BG.0, CHIP_BG.1, CHIP_BG.2, 1.0),
            );
            canvas.stroke_round_rect(
                hk_x0,
                hk_y0,
                hk_x1,
                hk_y1,
                7.0,
                1.0,
                (1.0, 1.0, 1.0, 0.08),
            );
            draw_aa_text(
                &mut canvas,
                RECT {
                    left: (hk_x0 + 5.0) as i32,
                    top: hk_y0 as i32,
                    right: (hk_x1 - 5.0) as i32,
                    bottom: hk_y1 as i32,
                },
                inp.hotkey_label,
                12,
                500,
                TEXT_MUTED,
                1.0,
                true,
            );

            // Subtle 1px vertical divider
            let div_x = x1 - 72.0;
            canvas.stroke_segment(div_x, y0 + 14.0, div_x, y1 - 14.0, 0.45, (1.0, 1.0, 1.0, 0.08));

            // Spacious borderless hover controls: [↗ Open app] and [× Hide]
            let open_cx = x1 - 56.0;
            let open_hov = inp.hover == HoverZone::OpenApp;
            if open_hov {
                canvas.fill_round_rect(
                    open_cx - 14.0,
                    cy - 14.0,
                    open_cx + 14.0,
                    cy + 14.0,
                    8.0,
                    (ICON_HOV_BG.0, ICON_HOV_BG.1, ICON_HOV_BG.2, 1.0),
                );
            }
            let ic_open = if open_hov {
                (TEXT_PRIMARY.0, TEXT_PRIMARY.1, TEXT_PRIMARY.2, 0.96)
            } else {
                (TEXT_DIM.0, TEXT_DIM.1, TEXT_DIM.2, 0.95)
            };
            canvas.stroke_segment(open_cx - 4.0, cy + 4.0, open_cx + 4.0, cy - 4.0, 0.80, ic_open);
            canvas.stroke_segment(open_cx - 0.8, cy - 4.0, open_cx + 4.0, cy - 4.0, 0.80, ic_open);
            canvas.stroke_segment(open_cx + 4.0, cy - 4.0, open_cx + 4.0, cy + 0.8, 0.80, ic_open);

            let close_cx = x1 - 23.0;
            let close_hov = inp.hover == HoverZone::CloseOrCancel;
            if close_hov {
                canvas.fill_round_rect(
                    close_cx - 14.0,
                    cy - 14.0,
                    close_cx + 14.0,
                    cy + 14.0,
                    8.0,
                    (ICON_HOV_BG.0, ICON_HOV_BG.1, ICON_HOV_BG.2, 1.0),
                );
            }
            let ic_close = if close_hov {
                (TEXT_PRIMARY.0, TEXT_PRIMARY.1, TEXT_PRIMARY.2, 0.96)
            } else {
                (TEXT_DIM.0, TEXT_DIM.1, TEXT_DIM.2, 0.95)
            };
            canvas.stroke_segment(close_cx - 4.0, cy - 4.0, close_cx + 4.0, cy + 4.0, 0.80, ic_close);
            canvas.stroke_segment(close_cx + 4.0, cy - 4.0, close_cx - 4.0, cy + 4.0, 0.80, ic_close);
        } else {
            // Active Expanded Bar (508x66): unmistakable tactile Stop button + live bars + roomy text
            let btn_cx = x0 + 32.0;
            match inp.phase {
                HudPhase::Listening => {
                    canvas.fill_round_rect(
                        btn_cx - 19.0,
                        cy - 19.0,
                        btn_cx + 19.0,
                        cy + 19.0,
                        11.0,
                        (ACCENT.0, ACCENT.1, ACCENT.2, 1.0),
                    );
                    // Crisp white Stop square inside
                    canvas.fill_round_rect(
                        btn_cx - 5.5,
                        cy - 5.5,
                        btn_cx + 5.5,
                        cy + 5.5,
                        2.5,
                        (1.0, 1.0, 1.0, 0.98),
                    );
                }
                HudPhase::LoadingModel | HudPhase::Transcribing => {
                    canvas.fill_round_rect(
                        btn_cx - 19.0,
                        cy - 19.0,
                        btn_cx + 19.0,
                        cy + 19.0,
                        11.0,
                        (BTN_BG.0, BTN_BG.1, BTN_BG.2, 1.0),
                    );
                    let pulse = (inp.tick as f32 * 0.22).sin() * 0.5 + 0.5;
                    canvas.fill_disc(
                        btn_cx,
                        cy,
                        5.0,
                        (WARN_AMBER.0, WARN_AMBER.1, WARN_AMBER.2, 0.55 + pulse * 0.45),
                    );
                }
                HudPhase::Done(_) => {
                    canvas.fill_round_rect(
                        btn_cx - 19.0,
                        cy - 19.0,
                        btn_cx + 19.0,
                        cy + 19.0,
                        11.0,
                        (OK_BG.0, OK_BG.1, OK_BG.2, 1.0),
                    );
                    let ok_rgba = (OK_GREEN.0, OK_GREEN.1, OK_GREEN.2, 1.0);
                    canvas.stroke_segment(btn_cx - 5.5, cy + 0.5, btn_cx - 1.2, cy + 4.8, 1.05, ok_rgba);
                    canvas.stroke_segment(btn_cx - 1.2, cy + 4.8, btn_cx + 6.0, cy - 4.2, 1.05, ok_rgba);
                }
                HudPhase::Error(_) => {
                    canvas.fill_round_rect(
                        btn_cx - 19.0,
                        cy - 19.0,
                        btn_cx + 19.0,
                        cy + 19.0,
                        11.0,
                        (BTN_BG.0, BTN_BG.1, BTN_BG.2, 1.0),
                    );
                    let err_rgba = (ACCENT.0, ACCENT.1, ACCENT.2, 1.0);
                    canvas.stroke_segment(btn_cx, cy - 6.0, btn_cx, cy + 1.5, 1.1, err_rgba);
                    canvas.fill_disc(btn_cx, cy + 5.5, 1.4, err_rgba);
                }
                HudPhase::Idle | HudPhase::Hidden => {}
            }

            let mut text_left = (x0 + 64.0) as i32;
            if matches!(inp.phase, HudPhase::Listening) {
                for (i, &b) in inp.bars.iter().enumerate() {
                    let bx = x0 + 62.0 + i as f32 * 5.5;
                    let bh = (5.0 + b * 22.0).clamp(5.0, 27.0);
                    canvas.fill_round_rect(
                        bx,
                        cy - bh * 0.5,
                        bx + 2.5,
                        cy + bh * 0.5,
                        1.25,
                        (TEXT_PRIMARY.0, TEXT_PRIMARY.1, TEXT_PRIMARY.2, 0.42 + b * 0.54),
                    );
                }
                text_left = (x0 + 110.0) as i32;
            }

            let show_cancel = matches!(inp.phase, HudPhase::Listening | HudPhase::LoadingModel);
            let text_right = if show_cancel {
                (x1 - 86.0) as i32
            } else {
                (x1 - 20.0) as i32
            };

            let (sub_txt, main_txt, main_col) = match inp.phase {
                HudPhase::LoadingModel => (
                    if inp.lang_es {
                        "Cargando modelo de voz…"
                    } else {
                        "Loading speech model…"
                    }
                    .to_string(),
                    if inp.lang_es {
                        "Esperá un segundo antes de hablar".to_string()
                    } else {
                        "Wait a second before speaking".to_string()
                    },
                    TEXT_MUTED,
                ),
                HudPhase::Listening => {
                    let sub = if inp.lang_es {
                        if inp.push_to_talk {
                            format!("Escuchando · Soltá {} para escribir", inp.hotkey_label)
                        } else {
                            format!("Escuchando · Clic en ■ o {} para escribir", inp.hotkey_label)
                        }
                    } else if inp.push_to_talk {
                        format!("Listening · Release {} to type", inp.hotkey_label)
                    } else {
                        format!("Listening · Click ■ or {} to type", inp.hotkey_label)
                    };
                    if inp.preview.is_empty() {
                        (
                            sub,
                            if inp.lang_es {
                                "Hablá ahora…".to_string()
                            } else {
                                "Speak now…".to_string()
                            },
                            TEXT_MUTED,
                        )
                    } else {
                        let chars: Vec<char> = inp.preview.chars().collect();
                        let shown = if chars.len() > 44 {
                            let tail: String = chars[chars.len() - 42..].iter().collect();
                            format!("…{tail}")
                        } else {
                            inp.preview.to_string()
                        };
                        (sub, shown, TEXT_PRIMARY)
                    }
                }
                HudPhase::Transcribing => (
                    if inp.lang_es {
                        "Transcribiendo"
                    } else {
                        "Transcribing"
                    }
                    .to_string(),
                    if inp.lang_es {
                        "Escribiendo en tu cursor…".to_string()
                    } else {
                        "Typing at cursor…".to_string()
                    },
                    TEXT_PRIMARY,
                ),
                HudPhase::Done(msg) => (
                    msg.clone(),
                    if inp.preview.is_empty() {
                        String::new()
                    } else {
                        let chars: Vec<char> = inp.preview.chars().collect();
                        if chars.len() > 48 {
                            let head: String = chars[..46].iter().collect();
                            format!("{head}…")
                        } else {
                            inp.preview.to_string()
                        }
                    },
                    TEXT_PRIMARY,
                ),
                HudPhase::Error(msg) => (
                    if inp.lang_es { "Aviso" } else { "Notice" }.to_string(),
                    msg.clone(),
                    TEXT_PRIMARY,
                ),
                HudPhase::Idle | HudPhase::Hidden => (String::new(), String::new(), TEXT_PRIMARY),
            };

            if main_txt.is_empty() {
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: text_left,
                        top: y0 as i32,
                        right: text_right,
                        bottom: y1 as i32,
                    },
                    &sub_txt,
                    15,
                    500,
                    TEXT_PRIMARY,
                    1.0,
                    false,
                );
            } else {
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: text_left,
                        top: (y0 + 11.0) as i32,
                        right: text_right,
                        bottom: (y0 + 28.0) as i32,
                    },
                    &sub_txt,
                    11,
                    500,
                    TEXT_DIM,
                    1.0,
                    false,
                );
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: text_left,
                        top: (y0 + 29.0) as i32,
                        right: text_right,
                        bottom: (y1 - 9.0) as i32,
                    },
                    &main_txt,
                    15,
                    500,
                    main_col,
                    1.0,
                    false,
                );
            }

            if show_cancel {
                let esc_x0 = x1 - 78.0;
                let esc_x1 = x1 - 45.0;
                let esc_y0 = cy - 11.0;
                let esc_y1 = cy + 11.0;
                canvas.fill_round_rect(
                    esc_x0,
                    esc_y0,
                    esc_x1,
                    esc_y1,
                    6.0,
                    (CHIP_BG.0, CHIP_BG.1, CHIP_BG.2, 1.0),
                );
                canvas.stroke_round_rect(
                    esc_x0,
                    esc_y0,
                    esc_x1,
                    esc_y1,
                    6.0,
                    1.0,
                    (1.0, 1.0, 1.0, 0.08),
                );
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: esc_x0 as i32,
                        top: esc_y0 as i32,
                        right: esc_x1 as i32,
                        bottom: esc_y1 as i32,
                    },
                    "Esc",
                    11,
                    500,
                    TEXT_DIM,
                    1.0,
                    true,
                );

                let close_cx = x1 - 25.0;
                let close_hov = inp.hover == HoverZone::CloseOrCancel;
                if close_hov {
                    canvas.fill_round_rect(
                        close_cx - 14.0,
                        cy - 14.0,
                        close_cx + 14.0,
                        cy + 14.0,
                        8.0,
                        (ICON_HOV_BG.0, ICON_HOV_BG.1, ICON_HOV_BG.2, 1.0),
                    );
                }
                let ic = if close_hov {
                    (TEXT_PRIMARY.0, TEXT_PRIMARY.1, TEXT_PRIMARY.2, 0.96)
                } else {
                    (TEXT_DIM.0, TEXT_DIM.1, TEXT_DIM.2, 0.95)
                };
                canvas.stroke_segment(close_cx - 4.0, cy - 4.0, close_cx + 4.0, cy + 4.0, 0.85, ic);
                canvas.stroke_segment(close_cx + 4.0, cy - 4.0, close_cx - 4.0, cy + 4.0, 0.85, ic);
            }
        }

        // Push premultiplied BGRA buffer atomically via UpdateLayeredWindow
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -sh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        if let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                ptr::copy_nonoverlapping(canvas.px.as_ptr(), bits as *mut u8, canvas.px.len());
                let old_bmp = SelectObject(mem_dc, dib);
                let dst_pt = pos.map(|(x, y)| POINT { x, y });
                let dst_ptr = dst_pt.as_ref().map(|p| p as *const POINT);
                let sz = SIZE { cx: sw, cy: sh };
                let src_pt = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    dst_ptr,
                    Some(&sz),
                    mem_dc,
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(mem_dc, old_bmp);
            }
            let _ = DeleteObject(dib);
        }
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }
}
