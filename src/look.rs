//! Theme, font and app icons.
use eframe::egui::{self, Color32, CornerRadius, FontFamily};
use windows_sys::Win32::{Graphics::Gdi::*, UI::Shell::ExtractIconExW, UI::WindowsAndMessaging::*};

pub const ACCENT: Color32 = Color32::from_rgb(99, 140, 255);

/// The bold font, for app names and headings.
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn apply(ctx: &egui::Context) {
    // Inter is built into the program, so it looks the same on every PC.
    let mut fonts = egui::FontDefinitions::default();
    let files: [(&str, &'static [u8]); 2] = [
        ("inter", include_bytes!("../assets/Inter-Regular.ttf")),
        ("bold", include_bytes!("../assets/Inter-Bold.ttf")),
    ];
    for (name, bytes) in files {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter".into());
    // A separate bold family, falling back to the regular fonts.
    let mut bold = proportional.clone();
    bold.insert(0, "bold".into());
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.interaction.selectable_labels = false;
        for font in style.text_styles.values_mut() {
            font.size *= 1.1;
        }
        let v = &mut style.visuals;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke.color = Color32::WHITE;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(8);
        }
    });
    let gray = Color32::from_gray;
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let v = &mut style.visuals;
        v.panel_fill = Color32::BLACK;
        v.window_fill = gray(12);
        v.extreme_bg_color = gray(10);
        v.faint_bg_color = gray(10);
        v.widgets.noninteractive.bg_stroke.color = gray(32);
        v.widgets.inactive.bg_fill = gray(24);
        v.widgets.inactive.weak_bg_fill = gray(24);
    });
    ctx.style_mut_of(egui::Theme::Light, |style| {
        style.visuals.panel_fill = Color32::WHITE;
        style.visuals.window_fill = gray(248);
    });
}

pub fn set_light(ctx: &egui::Context, light: bool) {
    ctx.set_theme(if light { egui::Theme::Light } else { egui::Theme::Dark });
}

/// The 32x32 icon stored in a program file.
pub fn icon(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut pixels = vec![0u8; 32 * 32 * 4];
    unsafe {
        let mut icon: HICON = std::ptr::null_mut();
        ExtractIconExW(wide.as_ptr(), 0, &mut icon, std::ptr::null_mut(), 1);
        if icon.is_null() {
            return None;
        }
        // Draw the icon into a bitmap so its pixels can be read.
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 32;
        info.bmiHeader.biHeight = -32; // top row first
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !bitmap.is_null() {
            let old = SelectObject(dc, bitmap);
            DrawIconEx(dc, 0, 0, icon, 32, 32, 0, std::ptr::null_mut(), DI_NORMAL);
            GdiFlush();
            std::ptr::copy_nonoverlapping(bits as *const u8, pixels.as_mut_ptr(), pixels.len());
            SelectObject(dc, old);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        DestroyIcon(icon);
    }
    // Windows gives BGRA; old icons have no transparency information.
    let has_alpha = pixels.chunks(4).any(|p| p[3] != 0);
    for p in pixels.chunks_mut(4) {
        p.swap(0, 2);
        if !has_alpha && p[..3] != [0, 0, 0] {
            p[3] = 255;
        }
    }
    let image = egui::ColorImage::from_rgba_premultiplied([32, 32], &pixels);
    Some(ctx.load_texture(path, image, egui::TextureOptions::LINEAR))
}
