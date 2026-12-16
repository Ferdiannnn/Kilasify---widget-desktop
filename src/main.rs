#![windows_subsystem = "windows"]

mod lyrics;
mod media;
mod storage;
mod widget;

use std::error::Error;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
use windows::core::{HSTRING, w};

fn main() -> Result<(), Box<dyn Error>> {
    let result = widget::run();
    if let Err(error) = &result {
        let message = HSTRING::from(format!("Kilasify tidak bisa dibuka.\n{error}"));
        unsafe { MessageBoxW(None, &message, w!("Kilasify"), MB_ICONERROR) };
    }
    result
}
