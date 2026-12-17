mod paint;
mod shell;

use crate::lyrics::{
    TimedLyrics,
    online::{Lookup, OnlineLyrics, Query, Status},
};
use crate::media::{Action, Controls, Cover, Media, MediaState, Track};
use crate::storage::{MAX_OFFSET, Position, Store, Visibility};
use paint::Canvas;
use std::cell::RefCell;
use std::error::Error as StdError;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow, ScreenToClient,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, Result, w};

pub const WIDTH: f32 = 464.;
const TIMER: usize = 1;
const FRAME_RATE: u32 = 16;
const IDLE_RATE: Duration = Duration::from_millis(160);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Expand,
    Menu,
    Previous,
    Play,
    Next,
    Import,
}

const BUTTONS: [Button; 6] = [
    Button::Expand,
    Button::Menu,
    Button::Previous,
    Button::Play,
    Button::Next,
    Button::Import,
];

#[derive(PartialEq)]
pub struct Visual {
    visibility: Visibility,
    clock: String,
    date: String,
    title: String,
    artist: String,
    cover: Option<Arc<Cover>>,
    playback: bool,
    playing: bool,
    controls: Controls,
    elapsed: String,
    duration: String,
    progress: Option<f32>,
    expanded: bool,
    online: bool,
    lyrics: LyricsView,
    scroll: f32,
    hover: Option<Button>,
    pressed: Option<Button>,
    focused: Option<Button>,
}

impl Visual {
    fn player_visible(&self) -> bool {
        self.visibility.spotify && self.playback
    }

    fn visible(&self, button: Button) -> bool {
        match button {
            Button::Menu => true,
            Button::Expand => self.visibility.lyrics || self.player_visible(),
            Button::Import => self.expanded && self.visibility.lyrics,
            _ => self.expanded && self.player_visible(),
        }
    }

    fn enabled(&self, button: Button) -> bool {
        match button {
            Button::Expand | Button::Menu => true,
            Button::Previous => self.controls.previous,
            Button::Play => self.controls.play_pause,
            Button::Next => self.controls.next,
            Button::Import => self.playback,
        }
    }
}

#[derive(PartialEq)]
pub enum LyricsView {
    Hidden,
    Timed {
        current: Vec<Part>,
        outgoing: Option<(String, u8)>,
        next: String,
    },
    Plain {
        text: String,
        waiting: bool,
    },
    Notice(&'static str),
}

#[derive(PartialEq)]
pub struct Part {
    text: String,
    progress: u16,
}

#[derive(Default)]
struct Fade {
    current: String,
    outgoing: Option<(String, Instant, u8)>,
    elapsed: Option<i64>,
}

impl Fade {
    fn update(
        &mut self,
        text: String,
        elapsed: i64,
        animate: bool,
        now: Instant,
    ) -> Option<(String, u8)> {
        let continuous = animate
            && self
                .elapsed
                .is_some_and(|previous| (0..=250).contains(&(elapsed - previous)));
        self.elapsed = Some(elapsed);
        if !continuous {
            self.outgoing = None;
        }
        if self.current != text {
            if continuous && !self.current.is_empty() {
                let alpha = if text.is_empty() { 255 } else { 89 };
                self.outgoing = Some((std::mem::take(&mut self.current), now, alpha));
            }
            self.current = text;
        }
        let (outgoing, started, alpha) = self.outgoing.as_ref()?;
        let amount = now.saturating_duration_since(*started).as_millis();
        if amount >= 160 {
            self.outgoing = None;
            return None;
        }
        Some((
            outgoing.clone(),
            (u128::from(*alpha) * (160 - amount) / 160) as u8,
        ))
    }
}

struct App {
    media: Media,
    lookup: Lookup,
    store: Store,
    canvas: Canvas,
    tray: shell::Tray,
    tooltips: Option<shell::Tooltips>,
    track: Option<Track>,
    imported: Option<TimedLyrics>,
    import_error: bool,
    automatic: bool,
    offset: i32,
    track_visible: bool,
    expanded: bool,
    fade: Fade,
    highlighted_lyrics: Option<usize>,
    hover: Option<Button>,
    pressed: Option<Button>,
    focused: Option<Button>,
    scroll: f32,
    animate: bool,
    next_frame: Instant,
    last_frame: Option<Visual>,
    timing_available: bool,
    height: f32,
    drag_start: Option<Position>,
    visibility: Visibility,
}

impl App {
    fn render(&mut self, hwnd: HWND, force: bool) -> Result<()> {
        let now = Instant::now();
        if !self.track_visible || !force && now < self.next_frame {
            return Ok(());
        }
        let media = self.media.read();
        let playback = match &media {
            MediaState::Active(playback) => Some(playback),
            _ => None,
        };
        let track = playback.map(|value| value.track());
        if track != self.track.as_ref() {
            self.track = track.cloned();
            self.imported = None;
            self.import_error = false;
            self.offset = 0;
            if let Some(track) = track {
                self.offset = self.store.offset(track);
                match self.store.lyrics(track) {
                    Ok(lyrics) => self.imported = lyrics,
                    Err(_) => self.import_error = true,
                }
            }
            self.fade = Fade::default();
            self.scroll = 0.;
        }

        let query = if self.visibility.lyrics && self.automatic && self.imported.is_none() {
            playback.and_then(Query::from_playback)
        } else {
            None
        };
        self.lookup.update(query, now);
        let online = match &self.lookup.status {
            Status::Found(lyrics) => Some(lyrics.as_ref()),
            _ => None,
        };
        let timed = self.imported.as_ref().or(match online {
            Some(OnlineLyrics::Timed(lyrics)) => Some(lyrics),
            _ => None,
        });
        let plain = match online {
            Some(OnlineLyrics::Plain(text)) => Some(text),
            _ => None,
        };
        let position = playback.and_then(|playback| playback.position_at(now));
        let duration = playback.and_then(|playback| playback.duration());
        let playing = playback.is_some_and(|playback| playback.playing());
        self.timing_available = self.visibility.lyrics && timed.is_some() && position.is_some();
        self.next_frame = if self.timing_available && playing {
            now
        } else {
            now + IDLE_RATE
        };

        let lyric_identity = timed.map(|item| item as *const TimedLyrics as usize);
        if lyric_identity != self.highlighted_lyrics {
            self.highlighted_lyrics = lyric_identity;
            self.fade = Fade::default();
            self.scroll = 0.;
        }
        let lyrics = if !self.visibility.lyrics {
            self.fade = Fade::default();
            LyricsView::Hidden
        } else if let Some((timed, position)) = timed.zip(position) {
            let elapsed = position.as_millis() as i64 + i64::from(self.offset);
            let frame = timed.at(elapsed);
            let mut current = Vec::new();
            if let Some(cue) = frame.current {
                let count = if self.expanded { cue.lines.len() } else { 1 };
                for line in cue.lines.iter().take(count) {
                    if !current.is_empty() {
                        current.push(Part {
                            text: "\n".into(),
                            progress: 0,
                        });
                    }
                    for word in line.parts(
                        frame.boundary,
                        duration.map(|duration| duration.as_millis() as i64),
                    ) {
                        let end = word.end.unwrap_or(word.start);
                        let progress = if elapsed < word.start {
                            0
                        } else if elapsed >= end {
                            1000
                        } else {
                            ((elapsed - word.start) * 1000 / (end - word.start)) as u16
                        };
                        current.push(Part {
                            text: word.text,
                            progress,
                        });
                    }
                }
            }
            let text = current.iter().map(|part| part.text.as_str()).collect();
            let outgoing = self
                .fade
                .update(text, elapsed, playing && self.animate, now);
            LyricsView::Timed {
                current,
                outgoing,
                next: frame.next.map_or_else(String::new, |cue| cue.text.clone()),
            }
        } else if let Some(text) = timed.map(|lyrics| &lyrics.text).or(plain) {
            self.fade = Fade::default();
            LyricsView::Plain {
                text: text.clone(),
                waiting: timed.is_some(),
            }
        } else {
            self.fade = Fade::default();
            LyricsView::Notice(match &media {
                MediaState::Unavailable => {
                    "Kilasify sedang mencoba terhubung kembali ke media Windows."
                }
                MediaState::Active(_) if !self.automatic && self.import_error => {
                    "File lirik tersimpan gagal dibaca."
                }
                MediaState::Active(_) if !self.automatic => {
                    "Lirik otomatis dimatikan. Aktifkan kembali lewat menu widget atau impor file .lrc."
                }
                MediaState::Active(_) if matches!(online, Some(OnlineLyrics::Instrumental)) => {
                    "Lagu ini tercatat sebagai instrumental."
                }
                MediaState::Active(_) => match self.lookup.status {
                    Status::Searching => "Mencari lirik di LRCLIB…",
                    Status::Missing => "Lirik untuk versi lagu ini belum tersedia di LRCLIB.",
                    Status::Offline => "LRCLIB belum bisa dihubungi. Kilasify akan mencoba lagi.",
                    Status::Delayed => "Pencarian lirik akan dilanjutkan sebentar lagi.",
                    _ => "Menunggu informasi lagu dari Spotify.",
                },
                _ => "Putar lagu di aplikasi Spotify.",
            })
        };

        let (clock, date) = local_time();
        let frame = Visual {
            visibility: self.visibility,
            clock,
            date,
            title: track.map_or("Spotify", |track| &track.title).into(),
            artist: if matches!(media, MediaState::Unavailable) {
                "Media Windows belum tersedia"
            } else {
                track.map_or("Belum ada lagu", |track| {
                    if track.artist.is_empty() {
                        "Spotify"
                    } else {
                        &track.artist
                    }
                })
            }
            .into(),
            cover: playback.and_then(|playback| playback.cover.clone()),
            playback: playback.is_some(),
            playing,
            controls: playback.map_or_else(Controls::default, |playback| playback.controls),
            elapsed: format_time(position.unwrap_or_default()),
            duration: format_time(duration.unwrap_or_default()),
            progress: duration.map(|duration| {
                (position.unwrap_or_default().as_secs_f64() / duration.as_secs_f64() * 280.).round()
                    as f32
                    / 280.
            }),
            expanded: self.expanded,
            online: online.is_some() && self.imported.is_none(),
            lyrics,
            scroll: self.scroll,
            hover: self.hover,
            pressed: self.pressed,
            focused: self.focused,
        };
        if force || self.last_frame.as_ref() != Some(&frame) {
            let dpi = unsafe { GetDpiForWindow(hwnd) };
            let height = self.canvas.present(hwnd, dpi, &frame)?;
            if let Some(tooltips) = &mut self.tooltips {
                tooltips.update(&frame, dpi);
            }
            if self.height != height {
                self.height = height;
                place(hwnd, None, false);
            }
            self.last_frame = Some(frame);
        }
        Ok(())
    }

    fn button_at(&self, point: (f32, f32)) -> Option<Button> {
        let frame = self.last_frame.as_ref()?;
        BUTTONS.into_iter().find(|&button| {
            frame.visible(button) && contains(button_rect(button, frame.player_visible()), point)
        })
    }

    fn save_position(&self, position: Option<Position>) {
        if self.store.save_position(position).is_err() {
            self.tray.warn("Posisi widget gagal disimpan.");
        }
    }
}

pub fn run() -> std::result::Result<(), Box<dyn StdError>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let _com = ComApartment;
    let store = Store::open()?;
    let saved = store.position();
    let automatic = store.automatic();
    let media = Media::start()?;
    let lookup = Lookup::start()?;
    let canvas = Canvas::new()?;
    let hwnd = create_window()?;
    let _window = OwnedWindow(hwnd);
    let tray = shell::Tray::new(hwnd)?;
    if shell::register_startup(&store).is_err() {
        tray.warn("Kilasify gagal didaftarkan ke Startup Windows.");
    }
    let tooltips = shell::Tooltips::new(hwnd).ok();
    let visibility = store.visibility();
    APP.set(Some(App {
        media,
        lookup,
        store,
        canvas,
        tray,
        tooltips,
        automatic,
        track: None,
        imported: None,
        import_error: false,
        offset: 0,
        track_visible: true,
        expanded: false,
        fade: Fade::default(),
        highlighted_lyrics: None,
        hover: None,
        pressed: None,
        focused: None,
        scroll: 0.,
        animate: animation_enabled(),
        next_frame: Instant::now(),
        last_frame: None,
        timing_available: false,
        height: 102.,
        drag_start: None,
        visibility,
    }));
    with_app(|app| app.render(hwnd, true)).transpose()?;
    place(hwnd, saved, true);
    unsafe {
        if SetTimer(Some(hwnd), TIMER, FRAME_RATE, None) == 0 {
            return Err(Error::from_thread().into());
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut message = MSG::default();
        loop {
            match GetMessageW(&mut message, None, 0, 0).0 {
                -1 => return Err(Error::from_thread().into()),
                0 => return Ok(()),
                _ => {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }
}

fn create_window() -> Result<HWND> {
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("KilasifyWidget");
        let style = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&style) == 0 {
            return Err(Error::from_thread());
        }
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class,
            w!("Kilasify"),
            WS_POPUP,
            0,
            0,
            (WIDTH * GetDpiForSystem() as f32 / 96.).round() as i32,
            102,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

fn with_app<R>(operation: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|slot| {
        slot.try_borrow_mut()
            .ok()
            .and_then(|mut app| app.as_mut().map(operation))
    })
}

fn redraw(hwnd: HWND) {
    let _ = with_app(|app| app.render(hwnd, true));
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER if wparam.0 == TIMER => {
            let _ = with_app(|app| app.render(hwnd, false));
        }
        WM_NCHITTEST => {
            let mut point = unpack(lparam);
            if unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
                let point = dip(hwnd, point);
                let hit = with_app(|app| {
                    if !contains(rect(12., 12., 440., app.height - 24.), point) {
                        HTTRANSPARENT
                    } else if contains(rect(13., 13., 438., 76.), point)
                        && app.button_at(point).is_none()
                    {
                        HTCAPTION as i32
                    } else {
                        HTCLIENT as i32
                    }
                })
                .unwrap_or(HTCLIENT as i32);
                return LRESULT(hit as isize);
            }
        }
        WM_SETCURSOR => {
            let mut point = POINT::default();
            if unsafe {
                GetCursorPos(&mut point).is_ok() && ScreenToClient(hwnd, &mut point).as_bool()
            } {
                let point = dip(hwnd, point);
                let cursor = with_app(|app| {
                    if app.button_at(point).is_some_and(|button| {
                        app.last_frame
                            .as_ref()
                            .is_some_and(|frame| frame.enabled(button))
                    }) {
                        IDC_HAND
                    } else if contains(rect(13., 13., 438., 76.), point)
                        && app.button_at(point).is_none()
                    {
                        IDC_SIZEALL
                    } else {
                        IDC_ARROW
                    }
                })
                .unwrap_or(IDC_ARROW);
                unsafe {
                    if let Ok(cursor) = LoadCursorW(None, cursor) {
                        SetCursor(Some(cursor));
                    }
                }
                return LRESULT(1);
            }
        }
        WM_MOUSEMOVE => {
            let point = dip(hwnd, unpack(lparam));
            if with_app(|app| {
                let old = app.hover;
                app.hover = app.button_at(point);
                old != app.hover
            })
            .unwrap_or(false)
            {
                redraw(hwnd);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
        }
        WM_MOUSELEAVE => {
            if with_app(|app| app.hover.take().is_some()).unwrap_or(false) {
                redraw(hwnd);
            }
        }
        WM_LBUTTONDOWN => {
            let point = dip(hwnd, unpack(lparam));
            if with_app(|app| {
                app.focused = None;
                app.pressed = app.button_at(point).filter(|&button| {
                    app.last_frame
                        .as_ref()
                        .is_some_and(|frame| frame.enabled(button))
                });
                app.pressed.is_some()
            })
            .unwrap_or(false)
            {
                unsafe {
                    SetCapture(hwnd);
                }
                redraw(hwnd);
            }
        }
        WM_LBUTTONUP => {
            let point = dip(hwnd, unpack(lparam));
            let button = with_app(|app| {
                app.pressed
                    .take()
                    .filter(|&button| app.button_at(point) == Some(button))
            })
            .flatten();
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(button) = button {
                activate(hwnd, button);
            }
            redraw(hwnd);
        }
        WM_MOUSEWHEEL => {
            let delta = (wparam.0 >> 16) as i16;
            let mut point = unpack(lparam);
            if unsafe { ScreenToClient(hwnd, &mut point) }.as_bool()
                && with_app(|app| {
                    let Some(frame) = app.last_frame.as_ref().filter(|frame| {
                        frame.expanded && matches!(frame.lyrics, LyricsView::Plain { .. })
                    }) else {
                        return false;
                    };
                    let point = dip(hwnd, point);
                    let top = card_top(frame.player_visible());
                    if !contains(rect(29., top, 406., app.height - top - 29.), point) {
                        return false;
                    }
                    app.scroll =
                        (app.scroll - f32::from(delta) / 3.).clamp(0., app.canvas.max_scroll());
                    true
                })
                .unwrap_or(false)
            {
                redraw(hwnd);
            }
        }
        WM_KEYDOWN if wparam.0 == VK_TAB.0 as usize => {
            let reverse = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            with_app(|app| {
                if let Some(frame) = &app.last_frame {
                    let available: Vec<_> = BUTTONS
                        .into_iter()
                        .filter(|&button| frame.visible(button) && frame.enabled(button))
                        .collect();
                    if !available.is_empty() {
                        let index = app.focused.and_then(|current| {
                            available.iter().position(|&candidate| candidate == current)
                        });
                        let selected = match (index, reverse) {
                            (None, false) => 0,
                            (None, true) => available.len() - 1,
                            (Some(index), false) => (index + 1) % available.len(),
                            (Some(index), true) => (index + available.len() - 1) % available.len(),
                        };
                        app.focused = Some(available[selected]);
                    }
                }
            });
            redraw(hwnd);
        }
        WM_KEYDOWN if wparam.0 == VK_RETURN.0 as usize || wparam.0 == VK_SPACE.0 as usize => {
            if let Some(Some(button)) = with_app(|app| {
                app.focused.filter(|&button| {
                    app.last_frame
                        .as_ref()
                        .is_some_and(|view| view.visible(button) && view.enabled(button))
                })
            }) {
                activate(hwnd, button);
                redraw(hwnd);
            }
        }
        WM_ENTERSIZEMOVE => {
            with_app(|app| app.drag_start = window_position(hwnd));
        }
        WM_EXITSIZEMOVE => {
            place(hwnd, None, false);
            if let Some(position) = window_position(hwnd) {
                with_app(|app| {
                    if app.drag_start.take().is_some_and(|start| start != position) {
                        app.save_position(Some(position));
                    }
                });
            }
        }
        WM_DISPLAYCHANGE => place(hwnd, None, false),
        WM_SETTINGCHANGE => {
            with_app(|app| app.animate = animation_enabled());
            place(hwnd, None, false);
        }
        WM_DPICHANGED => {
            if lparam.0 != 0 {
                let suggested = unsafe { *(lparam.0 as *const RECT) };
                move_window(hwnd, suggested.left, suggested.top);
            }
            redraw(hwnd);
        }
        WM_COMMAND if lparam.0 == 0 => command(hwnd, (wparam.0 & 0xffff) as u32),
        shell::TRAY_MESSAGE => match lparam.0 as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => show(hwnd),
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                let mut point = POINT::default();
                if unsafe { GetCursorPos(&mut point) }.is_ok() {
                    let _ = shell::tray_menu(hwnd, point);
                }
            }
            _ => {}
        },
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER);
            }
            APP.set(None);
            unsafe {
                PostQuitMessage(0);
            }
        }
        _ => {
            if shell::taskbar_recreated(message) {
                with_app(|app| app.tray.register());
            } else {
                return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
            }
        }
    }
    LRESULT(0)
}

fn activate(hwnd: HWND, button: Button) {
    match button {
        Button::Expand => {
            with_app(|app| {
                app.expanded = !app.expanded;
                app.fade = Fade::default();
            });
        }
        Button::Menu => {
            if let Some(state) = with_app(|app| shell::MenuState {
                automatic: app.automatic,
                sync_enabled: app.timing_available,
                offset: app.offset,
            }) {
                let mut anchor = POINT {
                    x: (411. * scale(hwnd)) as i32,
                    y: (70. * scale(hwnd)) as i32,
                };
                if unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut anchor) }
                    .as_bool()
                {
                    let _ = shell::widget_menu(hwnd, anchor, state);
                }
            }
        }
        Button::Previous | Button::Play | Button::Next => {
            let action = match button {
                Button::Previous => Action::Previous,
                Button::Next => Action::Next,
                _ => Action::PlayPause,
            };
            with_app(|app| app.media.send(action));
        }
        Button::Import => {
            let Some(track) = with_app(|app| app.track.clone()).flatten() else {
                return;
            };
            if let Ok(Some(path)) = shell::open_lyrics(hwnd, &track.title) {
                let error = with_app(|app| match app.store.import(&track, &path) {
                    Ok(lyrics) => {
                        if app.track.as_ref() == Some(&track) {
                            app.imported = Some(lyrics);
                            app.import_error = false;
                            app.fade = Fade::default();
                        }
                        None
                    }
                    Err(error) => Some(if error.kind() == std::io::ErrorKind::InvalidData {
                        error.to_string()
                    } else {
                        "File lirik gagal dibaca atau disimpan.".to_string()
                    }),
                })
                .flatten();
                if let Some(error) = error {
                    shell::warning(hwnd, "Impor lirik", &error);
                }
            }
        }
    }
}

fn command(hwnd: HWND, id: u32) {
    match id {
        shell::SHOW => show(hwnd),
        shell::RESET => {
            show(hwnd);
            place(hwnd, None, true);
            with_app(|app| app.save_position(None));
        }
        shell::HIDE => {
            with_app(|app| {
                app.track_visible = false;
                app.lookup.update(None, Instant::now());
            });
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        shell::EXIT => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        shell::SETTINGS => {
            if shell::settings(hwnd).is_err() {
                shell::warning(
                    hwnd,
                    "Pengaturan Kilasify",
                    "Jendela pengaturan gagal dibuka.",
                );
            }
        }
        shell::AUTOMATIC => {
            with_app(|app| {
                app.automatic = !app.automatic;
                if app.store.save_automatic(app.automatic).is_err() {
                    app.tray.warn("Pengaturan lirik gagal disimpan.");
                }
            });
            redraw(hwnd);
        }
        shell::SHOW_CLOCK | shell::SHOW_SPOTIFY | shell::SHOW_LYRICS => {
            with_app(|app| {
                let visible = match id {
                    shell::SHOW_CLOCK => &mut app.visibility.clock,
                    shell::SHOW_SPOTIFY => &mut app.visibility.spotify,
                    _ => &mut app.visibility.lyrics,
                };
                *visible = !*visible;
                app.hover = None;
                app.pressed = None;
                app.focused = None;
                if app.store.save_visibility(app.visibility).is_err() {
                    app.tray.warn("Pengaturan tampilan gagal disimpan.");
                }
            });
            redraw(hwnd);
        }
        shell::ADVANCE | shell::DELAY | shell::RESET_SYNC => {
            with_app(|app| {
                if let Some(track) = &app.track {
                    app.offset = match id {
                        shell::ADVANCE => app.offset + 100,
                        shell::DELAY => app.offset - 100,
                        _ => 0,
                    }
                    .clamp(-MAX_OFFSET, MAX_OFFSET);
                    app.fade = Fade::default();
                    if app.store.save_offset(track, app.offset).is_err() {
                        app.tray.warn("Sinkronisasi lirik gagal disimpan.");
                    }
                }
            });
            redraw(hwnd);
        }
        _ => {}
    }
}

fn show(hwnd: HWND) {
    with_app(|app| app.track_visible = true);
    redraw(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    place(hwnd, None, false);
}

fn animation_enabled() -> bool {
    let mut animate = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut animate as *mut BOOL).cast()),
            Default::default(),
        );
    }
    animate.as_bool()
}

fn window_position(hwnd: HWND) -> Option<Position> {
    let mut bounds = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut bounds).ok()?;
    }
    Some(Position {
        left: bounds.left,
        top: bounds.top,
    })
}

fn move_window(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

fn working_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .as_bool()
        .then_some(info.rcWork)
}

fn place(hwnd: HWND, saved: Option<Position>, reset: bool) {
    let mut bounds = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut bounds) }.is_err() {
        return;
    }
    let width = bounds.right - bounds.left;
    let height = bounds.bottom - bounds.top;
    let saved_area = saved.and_then(|pos| {
        let marker = POINT {
            x: pos.left.saturating_add(12),
            y: pos.top.saturating_add(12),
        };
        let area = working_area(unsafe { MonitorFromPoint(marker, Default::default()) })?;
        (marker.x >= area.left
            && marker.x < area.right
            && marker.y >= area.top
            && marker.y < area.bottom)
            .then_some((area, pos.left, pos.top))
    });
    let placement = saved_area.or_else(|| {
        if reset {
            let area = working_area(unsafe {
                MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
            })?;
            Some((
                area,
                area.left + (area.right - area.left - width) / 2,
                area.top + 10,
            ))
        } else {
            let area = working_area(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })?;
            Some((area, bounds.left, bounds.top))
        }
    });
    if let Some((area, x, y)) = placement {
        let left = x.clamp(area.left, (area.right - width).max(area.left));
        let top = y.clamp(area.top, (area.bottom - height).max(area.top));
        if (left, top) != (bounds.left, bounds.top) {
            move_window(hwnd, left, top);
        }
    }
}

pub fn button_rect(button: Button, playing: bool) -> D2D_RECT_F {
    match button {
        Button::Expand => rect(372., 36., 34., 34.),
        Button::Menu => rect(411., 36., 28., 34.),
        Button::Previous => rect(323., 102., 34., 34.),
        Button::Play => rect(362., 102., 34., 34.),
        Button::Next => rect(401., 102., 34., 34.),
        Button::Import => rect(366., card_top(playing) - 34., 69., 26.),
    }
}

pub fn card_top(playback: bool) -> f32 {
    if playback { 183. } else { 136. }
}

pub fn rect(x: f32, y: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

fn contains(area: D2D_RECT_F, (x, y): (f32, f32)) -> bool {
    (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
}

fn unpack(value: LPARAM) -> POINT {
    POINT {
        x: value.0 as i16 as i32,
        y: (value.0 >> 16) as i16 as i32,
    }
}

fn scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.
}

fn dip(hwnd: HWND, point: POINT) -> (f32, f32) {
    let scale = scale(hwnd);
    (point.x as f32 / scale, point.y as f32 / scale)
}

fn local_time() -> (String, String) {
    let time = unsafe { GetLocalTime() };
    let days = ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ];
    (
        format!("{:02}:{:02}", time.wHour, time.wMinute),
        format!(
            "{}, {} {} {}",
            days[time.wDayOfWeek as usize],
            time.wDay,
            months[time.wMonth as usize - 1],
            time.wYear
        ),
    )
}

fn format_time(value: Duration) -> String {
    format!("{}:{:02}", value.as_secs() / 60, value.as_secs() % 60)
}

struct ComApartment;
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct OwnedWindow(HWND);
impl Drop for OwnedWindow {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.0)).as_bool() {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}
