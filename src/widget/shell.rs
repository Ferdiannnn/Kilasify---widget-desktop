use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TOOLTIPS_CLASSW, TTF_SUBCLASS,
    TTM_ADDTOOLW, TTM_DELTOOLW, TTS_ALWAYSTIP, TTTOOLINFOW,
};
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, HSTRING, PCWSTR, PWSTR, Result, w};

use super::{BUTTONS, Button, Visual, button_rect};

pub const TRAY_MESSAGE: u32 = WM_APP + 1;
pub const SHOW: u32 = 1;
pub const RESET: u32 = 2;
pub const HIDE: u32 = 3;
pub const EXIT: u32 = 4;
pub const AUTOMATIC: u32 = 5;
pub const ADVANCE: u32 = 6;
pub const DELAY: u32 = 7;
pub const RESET_SYNC: u32 = 8;

pub struct Tray(NOTIFYICONDATAW);

impl Tray {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
        // Win32 encodes a numeric icon resource ID in the pointer parameter.
        let icon = unsafe { LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))? };
        let mut icon = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY_MESSAGE,
            hIcon: icon,
            ..Default::default()
        };
        write_text(&mut icon.szTip, "Kilasify");
        let tray = Self(icon);
        tray.register();
        Ok(tray)
    }

    pub fn register(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &self.0);
        }
    }

    pub fn warn(&self, message: &str) {
        let mut icon = self.0;
        icon.uFlags = NIF_INFO;
        icon.dwInfoFlags = NIIF_WARNING;
        write_text(&mut icon.szInfoTitle, "Kilasify");
        write_text(&mut icon.szInfo, message);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &icon);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
        }
    }
}

fn write_text(buffer: &mut [u16], text: &str) {
    let end = buffer.len() - 1;
    for (dest, unit) in buffer[..end].iter_mut().zip(text.encode_utf16()) {
        *dest = unit;
    }
}

pub fn taskbar_recreated(message: u32) -> bool {
    static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
    let registered =
        *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    registered != 0 && message == registered
}

pub fn tray_menu(hwnd: HWND, anchor: POINT) -> Result<u32> {
    let menu = Menu::new()?;
    menu.item(SHOW, "Tampilkan Kilasify", MF_STRING)?;
    menu.item(RESET, "Kembalikan ke tengah atas", MF_STRING)?;
    menu.item(HIDE, "Sembunyikan ke tray", MF_STRING)?;
    menu.item(0, "", MF_SEPARATOR)?;
    menu.item(EXIT, "Keluar dari Kilasify", MF_STRING)?;
    Ok(menu.show(hwnd, anchor))
}

pub struct MenuState {
    pub automatic: bool,
    pub sync_enabled: bool,
    pub offset: i32,
}

pub fn widget_menu(hwnd: HWND, anchor: POINT, state: MenuState) -> Result<u32> {
    let menu = Menu::new()?;
    menu.item(
        AUTOMATIC,
        "Lirik otomatis (LRCLIB)",
        if state.automatic {
            MF_CHECKED
        } else {
            MF_STRING
        },
    )?;
    let timing = Menu::new()?;
    timing.item(ADVANCE, "Majukan lirik 0,1 detik", MF_STRING)?;
    timing.item(DELAY, "Mundurkan lirik 0,1 detik", MF_STRING)?;
    timing.item(RESET_SYNC, "Reset sinkronisasi", MF_STRING)?;
    let label = if state.offset == 0 {
        "Sinkronisasi lirik".into()
    } else {
        format!(
            "Sinkronisasi lirik ({:+.1} dtk)",
            f64::from(state.offset) / 1000.
        )
        .replace('.', ",")
    };
    let flags = MF_POPUP
        | if state.sync_enabled {
            MF_STRING
        } else {
            MF_GRAYED
        };
    unsafe {
        AppendMenuW(menu.0, flags, timing.0.0 as usize, &HSTRING::from(label))?;
    }
    std::mem::forget(timing);
    menu.item(RESET, "Kembalikan ke tengah atas", MF_STRING)?;
    menu.item(HIDE, "Sembunyikan ke tray", MF_STRING)?;
    menu.item(0, "", MF_SEPARATOR)?;
    menu.item(EXIT, "Keluar dari Kilasify", MF_STRING)?;
    Ok(menu.show(hwnd, anchor))
}

struct Menu(HMENU);

impl Menu {
    fn new() -> Result<Self> {
        unsafe { CreatePopupMenu().map(Self) }
    }

    fn item(&self, id: u32, label: &str, flags: MENU_ITEM_FLAGS) -> Result<()> {
        unsafe { AppendMenuW(self.0, flags, id as usize, &HSTRING::from(label)) }
    }

    fn show(&self, hwnd: HWND, anchor: POINT) -> u32 {
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let command = TrackPopupMenu(
                self.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                anchor.x,
                anchor.y,
                None,
                hwnd,
                None,
            )
            .0 as u32;
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            command
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub fn open_lyrics(hwnd: HWND, track: &str) -> Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(format!("Pilih lirik untuk {track}")))?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: w!("Lirik bertanda waktu (*.lrc)"),
            pszSpec: w!("*.lrc"),
        }])?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        match dialog.Show(Some(hwnd)) {
            Err(error) if error.code().0 as u32 == 0x800704c7 => return Ok(None),
            result => result?,
        }
        let text = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        if text.is_null() {
            return Err(Error::from_thread());
        }
        let path = OsString::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        Ok(Some(PathBuf::from(path)))
    }
}

pub fn warning(hwnd: HWND, title: &str, message: &str) {
    unsafe {
        MessageBoxW(
            Some(hwnd),
            &HSTRING::from(message),
            &HSTRING::from(title),
            MB_ICONWARNING,
        );
    }
}

pub struct Tooltips {
    hwnd: HWND,
    owner: HWND,
    labels: Vec<(usize, HSTRING)>,
    layout: Option<(u32, bool, bool, bool)>,
}

impl Tooltips {
    pub fn new(owner: HWND) -> Result<Self> {
        let init = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        unsafe {
            if !InitCommonControlsEx(&init).as_bool() {
                return Err(Error::from_thread());
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                TOOLTIPS_CLASSW,
                None,
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                Some(owner),
                None,
                None,
                None,
            )?;
            Ok(Self {
                hwnd,
                owner,
                labels: Vec::new(),
                layout: None,
            })
        }
    }

    pub fn update(&mut self, view: &Visual, dpi: u32) {
        let layout = (dpi, view.expanded, view.playback, view.playing);
        if self.layout == Some(layout) {
            return;
        }
        self.layout = Some(layout);
        for (id, _) in self.labels.drain(..) {
            let tool = tool_info(self.owner, id);
            unsafe {
                SendMessageW(
                    self.hwnd,
                    TTM_DELTOOLW,
                    None,
                    Some(LPARAM((&tool as *const TTTOOLINFOW) as isize)),
                );
            }
        }

        let scale = f64::from(dpi) / 96.;
        for (index, button) in BUTTONS.into_iter().enumerate() {
            if !view.visible(button) {
                continue;
            }
            let id = index + 1;
            let label = match button {
                Button::Expand => {
                    if view.expanded {
                        "Tutup panel musik dan lirik"
                    } else {
                        "Buka panel musik dan lirik"
                    }
                }
                Button::Menu => "Opsi widget",
                Button::Previous => "Lagu sebelumnya",
                Button::Next => "Lagu berikutnya",
                Button::Play => {
                    if view.playing {
                        "Jeda"
                    } else {
                        "Putar"
                    }
                }
                Button::Import => "Impor file lirik LRC",
            };
            let label = HSTRING::from(label);
            let bounds = button_rect(button, view.playback);
            let px = |value| (scale * f64::from(value)).round() as i32;
            let tool = TTTOOLINFOW {
                uFlags: TTF_SUBCLASS,
                rect: RECT {
                    left: px(bounds.left),
                    right: px(bounds.right),
                    top: px(bounds.top),
                    bottom: px(bounds.bottom),
                },
                lpszText: PWSTR(label.as_ptr().cast_mut()),
                ..tool_info(self.owner, id)
            };
            unsafe {
                SendMessageW(
                    self.hwnd,
                    TTM_ADDTOOLW,
                    None,
                    Some(LPARAM((&tool as *const TTTOOLINFOW) as isize)),
                );
            }
            self.labels.push((id, label));
        }
    }
}

fn tool_info(owner: HWND, id: usize) -> TTTOOLINFOW {
    TTTOOLINFOW {
        cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
        hwnd: owner,
        uId: id,
        ..Default::default()
    }
}

impl Drop for Tooltips {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
