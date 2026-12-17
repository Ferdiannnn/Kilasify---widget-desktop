use super::{Button, LyricsView, Part, Visual, WIDTH, button_rect, card_top, rect};
use crate::media::Cover;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{Error, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

const INK: u32 = 0xF1F7F4;
const MUTED: u32 = 0xAABBB3;
const MINT: u32 = 0x8DF2BC;
const RULE: u32 = 0x313D39;
const WAITING: u32 = 0xA2B4AA;
const SUNG: u32 = 0x7EE8AE;

#[derive(Default)]
struct Theme {
    base: Option<u32>,
}

impl Theme {
    fn accent(&self, fallback: u32) -> u32 {
        self.base.map_or(fallback, |base| blend(base, 0xFFFFFF, 60))
    }

    fn surface(&self, fallback: u32, amount: u32) -> u32 {
        self.base
            .map_or(fallback, |base| blend(0x121416, base, amount))
    }

    fn active(&self) -> u32 {
        self.base
            .map_or(0xC3FFE1, |_| blend(self.accent(MINT), 0xFFFFFF, 45))
    }
}

fn blend(from: u32, to: u32, amount: u32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |color, shift| {
        let a = (from >> shift) & 255;
        let b = (to >> shift) & 255;
        color | (((a * (100 - amount) + b * amount) / 100) << shift)
    })
}

pub struct Canvas {
    theme: Theme,
    factory: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    fonts: Vec<IDWriteTextFormat>,
    solid: ID2D1SolidColorBrush,
    surface: Option<Surface>,
    max_scroll: f32,
}

#[derive(Clone, Copy)]
enum Font {
    Clock,
    Title,
    Small,
    Body,
    Active,
    Compact,
    Button,
}

impl Canvas {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let solid = target.CreateSolidColorBrush(&color(INK), None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = Vec::new();
            for (index, (size, semibold)) in [
                (27., true),
                (14., true),
                (11., false),
                (13., false),
                (17., true),
                (13., true),
                (12., false),
            ]
            .into_iter()
            .enumerate()
            {
                let family = if index == 0 {
                    w!("Segoe UI Variable Display")
                } else {
                    w!("Segoe UI")
                };
                let weight = if semibold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                };
                let format = write.CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("id-ID"),
                )?;
                fonts.push(format);
            }
            Ok(Self {
                theme: Theme::default(),
                factory,
                target,
                write,
                fonts,
                solid,
                surface: None,
                max_scroll: 0.,
            })
        }
    }

    pub fn present(&mut self, hwnd: HWND, dpi: u32, view: &Visual) -> Result<f32> {
        self.theme.base = view.cover.as_ref().and_then(|cover| cover.dominant);
        let prepared = self.prepare(view)?;
        self.max_scroll = prepared
            .plain
            .as_ref()
            .map_or(0., |(_, _, height, full)| full - height);
        let height = prepared.height;
        let px = dpi as f32 / 96.0;
        let size = SIZE {
            cx: (WIDTH * px).round() as i32,
            cy: (height * px).round() as i32,
        };
        if self
            .surface
            .as_ref()
            .is_none_or(|surface| surface.size.cx != size.cx || surface.size.cy != size.cy)
        {
            let surface = Surface::new(size)?;
            unsafe {
                self.target.BindDC(
                    surface.dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: size.cx,
                        bottom: size.cy,
                    },
                )?;
            }
            self.surface = Some(surface);
        }
        unsafe {
            self.target.SetDpi(dpi as f32, dpi as f32);
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F::default()));
        }
        let drawn = self.draw(view, &prepared);
        unsafe {
            self.target.EndDraw(None, None)?;
        }
        drawn?;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                None,
                Some(&size),
                Some(self.surface.as_ref().unwrap().dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
        }
        Ok(height)
    }

    pub fn max_scroll(&self) -> f32 {
        self.max_scroll
    }

    fn prepare(&self, view: &Visual) -> Result<Layout> {
        let mut result = Layout {
            height: 102.,
            current: None,
            next: None,
            plain: None,
            plain_scroll: 0.,
            message: None,
            card_height: 0.,
        };
        if !view.expanded {
            if let LyricsView::Timed {
                current, outgoing, ..
            } = &view.lyrics
                && (!current.is_empty() || outgoing.is_some())
            {
                result.height += 34.;
            }
            return Ok(result);
        }

        let mut inner = 0.;
        match &view.lyrics {
            LyricsView::Hidden => {
                if view.player_visible() {
                    result.height = card_top(true) - 22.;
                }
                return Ok(result);
            }
            LyricsView::Timed {
                current,
                outgoing,
                next,
            } => {
                if !current.is_empty() || outgoing.is_some() {
                    let text = if current.is_empty() {
                        outgoing.as_ref().unwrap().0.clone()
                    } else {
                        part_text(current)
                    };
                    let layout = self.layout(&text, Font::Active, 380., 72., true, false)?;
                    let height = text_height(&layout)?.clamp(23., 72.);
                    result.current = Some((layout, height));
                    inner += height;
                }
                if !next.is_empty() {
                    let layout = self.layout(next, Font::Body, 380., 42., true, true)?;
                    let height = text_height(&layout)?.min(42.);
                    inner += height + if result.current.is_some() { 3. } else { 0. };
                    result.next = Some(layout);
                }
            }
            LyricsView::Plain { text, waiting } => {
                let label = if *waiting {
                    "Menunggu posisi putar dari Spotify."
                } else {
                    "Lirik ini tersedia tanpa penanda waktu."
                };
                let note = self.layout(label, Font::Small, 380., 72., false, true)?;
                let full = self.layout(text, Font::Body, 380., 100_000., true, false)?;
                let full_height = text_height(&full)?;
                let height = full_height.min(104.);
                inner = text_height(&note)? + 7. + height;
                result.plain_scroll = view.scroll.clamp(0., (full_height - height).max(0.));
                result.plain = Some((note, full, height, full_height));
            }
            LyricsView::Notice(text) => {
                let layout = self.layout(text, Font::Body, 380., 100., true, false)?;
                inner = text_height(&layout)?;
                result.message = Some(layout);
            }
        }
        result.card_height = inner.round() + 22.;
        result.height = card_top(view.player_visible()) + result.card_height + 29.;
        Ok(result)
    }

    fn draw(&self, view: &Visual, prepared: &Layout) -> Result<()> {
        let body = rect(12., 12., 440., prepared.height - 24.);
        for radius in (1..=11).rev() {
            let outer = radius as f32;
            let shadow = rect(
                body.left - outer,
                body.top - outer + 2.,
                440. + 2. * outer,
                body.bottom - body.top + 2. * outer,
            );
            self.fill(
                shadow,
                22. + outer,
                with_alpha(0, 0.018 + (11. - outer) * 0.004),
            );
        }
        let gradient = self.gradient(
            point(12., 12.),
            point(452., body.bottom),
            &[
                (0., self.theme.surface(0x202B27, 19)),
                (0.65, self.theme.surface(0x141D1A, 7)),
            ],
        )?;
        unsafe {
            self.target
                .FillRoundedRectangle(&rounded(body, 22.), &gradient);
        }
        self.outline(
            rect(12.5, 12.5, 439., prepared.height - 25.),
            21.5,
            self.theme.surface(RULE, 28),
        );
        self.fill(rect(217., 20., 30., 3.), 1.5, color(0x52635B));

        if view.visibility.clock {
            self.label(&view.clock, Font::Clock, 29., 25., 99., INK)?;
            self.label(&view.date, Font::Small, 30., 61., 97., MUTED)?;
            if view.visibility.spotify {
                self.fill(rect(130., 36., 1., 34.), 0., color(RULE));
            }
        }
        if view.visibility.spotify {
            let album_x = if view.visibility.clock { 143. } else { 29. };
            let text_x = album_x + 48.;
            self.album(view.cover.as_deref(), album_x)?;
            self.label(&view.title, Font::Title, text_x, 35., 361. - text_x, INK)?;
            self.label(&view.artist, Font::Small, text_x, 57., 361. - text_x, MUTED)?;
        }
        if view.visible(Button::Expand) {
            self.button(Button::Expand, view)?;
        }
        self.button(Button::Menu, view)?;

        if !view.expanded || !view.visible(Button::Expand) {
            if let LyricsView::Timed {
                current, outgoing, ..
            } = &view.lyrics
                && (!current.is_empty() || outgoing.is_some())
            {
                self.fill(
                    rect(29., 84., 406., 27.),
                    9.,
                    color(self.theme.surface(0x101815, 5)),
                );
                self.lyric_line(current, outgoing.as_ref(), None, 39., 89., 386., 17., true)?;
            }
            return Ok(());
        }

        self.fill(rect(29., 89., 406., 1.), 0., color(RULE));
        if view.player_visible() {
            if let Some(progress) = view.progress {
                self.fill(
                    rect(29., 107., 280., 4.),
                    0.,
                    color(self.theme.surface(0x36473F, 38)),
                );
                self.fill(
                    rect(29., 107., 280. * progress, 4.),
                    0.,
                    color(self.theme.accent(MINT)),
                );
                self.label(&view.elapsed, Font::Small, 29., 116., 80., MUTED)?;
                let duration = self.layout(&view.duration, Font::Small, 80., 24., false, true)?;
                unsafe {
                    duration.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                }
                self.draw_text(&duration, 229., 116., color(MUTED));
            }
            self.button(Button::Previous, view)?;
            self.button(Button::Play, view)?;
            self.button(Button::Next, view)?;
        }

        if matches!(&view.lyrics, LyricsView::Hidden) {
            return Ok(());
        }
        let top = card_top(view.player_visible());
        self.label(
            if view.online {
                "Lirik · LRCLIB"
            } else {
                "Lirik"
            },
            Font::Title,
            29.,
            top - 29.,
            180.,
            INK,
        )?;
        self.button(Button::Import, view)?;
        self.fill(
            rect(29., top, 406., prepared.card_height),
            12.,
            color(self.theme.surface(0x101815, 5)),
        );
        self.outline(
            rect(29.5, top + 0.5, 405., prepared.card_height - 1.),
            11.5,
            self.theme.surface(0x293832, 24),
        );
        let mut y = top + 11.;
        if let LyricsView::Timed {
            current, outgoing, ..
        } = &view.lyrics
        {
            if let Some((layout, height)) = &prepared.current {
                self.lyric_line(
                    current,
                    outgoing.as_ref(),
                    Some(layout),
                    42.,
                    y,
                    380.,
                    *height,
                    false,
                )?;
                y += height + 3.;
            }
            if let Some(next) = &prepared.next {
                self.draw_text_clipped(next, rect(42., y, 380., 42.), color(MUTED));
            }
        }
        if let Some(message) = &prepared.message {
            self.draw_text(message, 42., y, color(MUTED));
        }
        if let Some((note, text, height, full_height)) = &prepared.plain {
            self.draw_text(note, 42., y, color(MUTED));
            y += text_height(note)? + 7.;
            let scroll = prepared.plain_scroll;
            unsafe {
                self.target
                    .PushAxisAlignedClip(&rect(42., y, 380., *height), D2D1_ANTIALIAS_MODE_ALIASED);
            }
            self.draw_text(text, 42., y - scroll, color(INK));
            unsafe {
                self.target.PopAxisAlignedClip();
            }
            if full_height > height {
                let thumb = height * height / full_height;
                let offset = (height - thumb) * scroll / (full_height - height);
                self.fill(rect(421., y + offset, 2., thumb), 1., color(0x52635B));
            }
        }
        Ok(())
    }

    fn album(&self, cover: Option<&Cover>, x: f32) -> Result<()> {
        let area = rect(x, 34., 38., 38.);
        self.fill(area, 10., color(0x294037));
        if let Some(cover) = cover {
            let properties = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.,
                dpiY: 96.,
            };
            unsafe {
                let bitmap = self.target.CreateBitmap(
                    D2D_SIZE_U {
                        width: Cover::SIZE,
                        height: Cover::SIZE,
                    },
                    Some(cover.bgra.as_ptr().cast()),
                    Cover::SIZE * 4,
                    &properties,
                )?;
                let brush = self.target.CreateBitmapBrush(&bitmap, None, None)?;
                let scale = 38. / Cover::SIZE as f32;
                brush.SetTransform(&Matrix3x2 {
                    M11: scale,
                    M12: 0.,
                    M21: 0.,
                    M22: scale,
                    M31: area.left,
                    M32: area.top,
                });
                self.target
                    .FillRoundedRectangle(&rounded(area, 10.), &brush);
            }
        } else {
            self.polygon(
                &[
                    (x + 17., 46.5),
                    (x + 26., 44.),
                    (x + 26., 57.),
                    (x + 23.5, 57.),
                    (x + 23.5, 48.),
                    (x + 19.5, 49.),
                    (x + 19.5, 60.),
                    (x + 17., 60.),
                ],
                MINT,
            )?;
            self.ellipse(x + 15.6, 60., 3.6, 2.4, MINT);
            self.ellipse(x + 22.4, 57.3, 3.6, 2.4, MINT);
        }
        Ok(())
    }

    fn button(&self, button: Button, view: &Visual) -> Result<()> {
        let area = button_rect(button, view.player_visible());
        let enabled = view.enabled(button);
        let hovered = enabled && view.hover == Some(button);
        let active = hovered && view.pressed == Some(button);
        let selected = button == Button::Play;
        let alpha = if enabled { 1. } else { 0.42 };
        let background = if active {
            0x465950
        } else if hovered {
            0x35443E
        } else if selected {
            self.theme.surface(0x314B3E, 34)
        } else {
            0x24302C
        };
        if button != Button::Menu || hovered {
            self.fill(
                rect(
                    area.left + 0.5,
                    area.top + 0.5,
                    area.right - area.left - 1.,
                    area.bottom - area.top - 1.,
                ),
                10.,
                with_alpha(background, alpha),
            );
        }
        if view.focused == Some(button) || selected {
            self.outline(
                rect(
                    area.left + 0.5,
                    area.top + 0.5,
                    area.right - area.left - 1.,
                    area.bottom - area.top - 1.,
                ),
                10.,
                if view.focused == Some(button) {
                    self.theme.accent(MINT)
                } else {
                    self.theme.surface(0x557465, 53)
                },
            );
        }
        let x = (area.left + area.right) * 0.5;
        let y = (area.top + area.bottom) * 0.5;
        match button {
            Button::Expand => {
                let sign = if view.expanded { -1. } else { 1. };
                self.line((x - 4., y - sign), (x, y + 3. * sign), INK, 1.6);
                self.line((x, y + 3. * sign), (x + 4., y - sign), INK, 1.6);
            }
            Button::Menu => {
                for shift in [-4.75, 0., 4.75] {
                    self.ellipse(x + shift, y, 1.1, 1.1, MUTED);
                }
            }
            Button::Play if view.playing => {
                let accent = with_alpha(self.theme.accent(MINT), alpha);
                self.fill(rect(x - 4., y - 5.5, 3., 11.), 0., accent);
                self.fill(rect(x + 1., y - 5.5, 3., 11.), 0., accent);
            }
            Button::Play => self.polygon_alpha(
                &[(x - 3., y - 5.5), (x + 6., y), (x - 3., y + 5.5)],
                self.theme.accent(MINT),
                alpha,
            )?,
            Button::Previous | Button::Next => {
                let sign = if button == Button::Previous { -1. } else { 1. };
                self.fill(
                    rect(x + sign * 4. - 1., y - 5.5, 2., 11.),
                    0.,
                    with_alpha(INK, alpha),
                );
                self.polygon_alpha(
                    &[
                        (x - sign * 4., y - 5.5),
                        (x + sign * 3., y),
                        (x - sign * 4., y + 5.5),
                    ],
                    INK,
                    alpha,
                )?;
            }
            Button::Import => {
                let label = self.layout(
                    "Impor .lrc",
                    Font::Button,
                    area.right - area.left,
                    20.,
                    false,
                    true,
                )?;
                unsafe {
                    label.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
                self.draw_text(&label, area.left, area.top + 4., with_alpha(INK, alpha));
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn lyric_line(
        &self,
        parts: &[Part],
        outgoing: Option<&(String, u8)>,
        prepared: Option<&IDWriteTextLayout>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        compact: bool,
    ) -> Result<()> {
        let font = if compact { Font::Compact } else { Font::Active };
        let area = rect(x, y, width, height);
        if let Some((text, opacity)) = outgoing {
            let layout = self.layout(text, font, width, height, !compact, compact)?;
            self.draw_text_clipped(
                &layout,
                area,
                with_alpha(self.theme.accent(MINT), f32::from(*opacity) / 255.),
            );
        }
        if parts.is_empty() {
            return Ok(());
        }
        let owned;
        let layout = if let Some(layout) = prepared {
            layout
        } else {
            owned = self.layout(&part_text(parts), font, width, height, !compact, compact)?;
            &owned
        };
        unsafe {
            let sung = self
                .target
                .CreateSolidColorBrush(&color(self.theme.accent(SUNG)), None)?;
            let active_color = self.theme.active();
            let active = self
                .target
                .CreateSolidColorBrush(&color(active_color), None)?;
            let mut start = 0;
            for part in parts {
                let length = part.text.encode_utf16().count() as u32;
                let range = DWRITE_TEXT_RANGE {
                    startPosition: start,
                    length,
                };
                start += length;
                if part.progress == 0 || length == 0 {
                    continue;
                }
                if part.progress >= 1000 {
                    layout.SetDrawingEffect(&sung, range)?;
                    continue;
                }
                let mut hits = [DWRITE_HIT_TEST_METRICS::default(); 4];
                let mut count = 0;
                if layout
                    .HitTestTextRange(
                        range.startPosition,
                        length,
                        x,
                        y,
                        Some(&mut hits),
                        &mut count,
                    )
                    .is_ok()
                    && count == 1
                    && hits[0].width > 0.
                {
                    let hit = hits[0];
                    let fraction = f32::from(part.progress) / 1000.;
                    let brush = self.gradient(
                        point(hit.left, y),
                        point(hit.left + hit.width, y),
                        &[
                            ((fraction - 0.08).max(0.), active_color),
                            ((fraction + 0.04).min(1.), WAITING),
                        ],
                    )?;
                    layout.SetDrawingEffect(&brush, range)?;
                } else {
                    layout.SetDrawingEffect(&active, range)?;
                }
            }
        }
        self.draw_text_clipped(layout, area, color(WAITING));
        Ok(())
    }

    fn layout(
        &self,
        text: &str,
        font: Font,
        width: f32,
        height: f32,
        wrap: bool,
        ellipsis: bool,
    ) -> Result<IDWriteTextLayout> {
        let format = &self.fonts[font as usize];
        let text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self.write.CreateTextLayout(&text, format, width, height)?;
            layout.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            if ellipsis {
                let sign = self.write.CreateEllipsisTrimmingSign(format)?;
                layout.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &sign,
                )?;
            }
            Ok(layout)
        }
    }

    fn label(&self, text: &str, font: Font, x: f32, y: f32, width: f32, rgb: u32) -> Result<()> {
        let layout = self.layout(text, font, width, 37., false, true)?;
        self.draw_text(&layout, x, y, color(rgb));
        Ok(())
    }

    fn draw_text(&self, layout: &IDWriteTextLayout, x: f32, y: f32, color: D2D1_COLOR_F) {
        unsafe {
            self.solid.SetColor(&color);
            self.target.DrawTextLayout(
                point(x, y),
                layout,
                &self.solid,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }

    fn draw_text_clipped(&self, layout: &IDWriteTextLayout, area: D2D_RECT_F, color: D2D1_COLOR_F) {
        unsafe {
            self.target
                .PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
        }
        self.draw_text(layout, area.left, area.top, color);
        unsafe {
            self.target.PopAxisAlignedClip();
        }
    }

    fn fill(&self, area: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        unsafe {
            self.solid.SetColor(&color);
            if radius == 0. {
                self.target.FillRectangle(&area, &self.solid);
            } else {
                self.target
                    .FillRoundedRectangle(&rounded(area, radius), &self.solid);
            }
        }
    }

    fn outline(&self, area: D2D_RECT_F, radius: f32, rgb: u32) {
        unsafe {
            self.solid.SetColor(&color(rgb));
            self.target
                .DrawRoundedRectangle(&rounded(area, radius), &self.solid, 1., None);
        }
    }

    fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, width: f32) {
        unsafe {
            self.solid.SetColor(&color(rgb));
            self.target
                .DrawLine(point(a.0, a.1), point(b.0, b.1), &self.solid, width, None);
        }
    }

    fn ellipse(&self, x: f32, y: f32, rx: f32, ry: f32, rgb: u32) {
        unsafe {
            self.solid.SetColor(&color(rgb));
            self.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: point(x, y),
                    radiusX: rx,
                    radiusY: ry,
                },
                &self.solid,
            );
        }
    }

    fn polygon(&self, points: &[(f32, f32)], rgb: u32) -> Result<()> {
        self.polygon_alpha(points, rgb, 1.)
    }

    fn polygon_alpha(&self, points: &[(f32, f32)], rgb: u32, alpha: f32) -> Result<()> {
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let (first, rest) = points.split_first().expect("icon has points");
            sink.BeginFigure(point(first.0, first.1), D2D1_FIGURE_BEGIN_FILLED);
            for &(x, y) in rest {
                sink.AddLine(point(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.solid.SetColor(&with_alpha(rgb, alpha));
            self.target.FillGeometry(&path, &self.solid, None);
            Ok(())
        }
    }

    fn gradient(
        &self,
        start: Vector2,
        end: Vector2,
        stops: &[(f32, u32)],
    ) -> Result<ID2D1LinearGradientBrush> {
        let stops: Vec<_> = stops
            .iter()
            .map(|&(position, rgb)| D2D1_GRADIENT_STOP {
                position,
                color: color(rgb),
            })
            .collect();
        unsafe {
            let stops = self.target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            self.target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: start,
                    endPoint: end,
                },
                None,
                &stops,
            )
        }
    }
}

struct Layout {
    height: f32,
    current: Option<(IDWriteTextLayout, f32)>,
    next: Option<IDWriteTextLayout>,
    plain: Option<(IDWriteTextLayout, IDWriteTextLayout, f32, f32)>,
    plain_scroll: f32,
    message: Option<IDWriteTextLayout>,
    card_height: f32,
}

struct Surface {
    size: SIZE,
    dc: HDC,
    bitmap: HBITMAP,
    default: HGDIOBJ,
}

impl Surface {
    fn new(size: SIZE) -> Result<Self> {
        let bitmap_info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let bitmap = CreateDIBSection(
                None,
                &bitmap_info,
                DIB_RGB_COLORS,
                &mut std::ptr::null_mut(),
                None,
                0,
            )?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let error = Error::from_thread();
                let _ = DeleteObject(bitmap.into());
                return Err(error);
            }
            let default = SelectObject(dc, bitmap.into());
            Ok(Self {
                size,
                dc,
                bitmap,
                default,
            })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.default);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn part_text(parts: &[Part]) -> String {
    parts.iter().map(|part| part.text.as_str()).collect()
}

fn text_height(layout: &IDWriteTextLayout) -> Result<f32> {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    unsafe {
        layout.GetMetrics(&mut metrics)?;
    }
    Ok(metrics.height)
}

fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn rounded(rect: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    }
}

fn color(rgb: u32) -> D2D1_COLOR_F {
    with_alpha(rgb, 1.)
}

fn with_alpha(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (rgb >> 16) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a: alpha,
    }
}
