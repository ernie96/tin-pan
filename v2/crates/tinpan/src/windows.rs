//! Tin Pan's open windows: the main one, Create and the forms that stay open. Which was last in front, and
//! F6 and Shift+F6 to go round them.

use tinpan_core::i18n::t;
use wxdragon::prelude::*;

use crate::create_window::CreateWindow;
use crate::{App, speech};

thread_local! {
    /// The forms open now, in the order they opened, for F6.
    static OPEN: std::cell::RefCell<Vec<Dialog>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The Tin Pan window last in front: None for the main window, or Create or a form.
    static ACTIVE: std::cell::Cell<Option<Dialog>> = const { std::cell::Cell::new(None) };
    /// The main window, for what has to reach it while the app is busy with a dialog.
    static MAIN: std::cell::Cell<Option<Frame>> = const { std::cell::Cell::new(None) };
}

/// Tin Pan's main window, once it's made.
pub fn set_main(frame: &Frame) {
    MAIN.set(Some(*frame));
    track_active(frame, None);
}

/// Puts Tin Pan's icon on its window: the pictures in the exe (build.rs) that fit the title bar and the taskbar.
#[cfg(windows)]
pub fn set_icon(frame: &Frame) {
    use ::windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use ::windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON};
    use ::windows::core::PCWSTR;

    let window = HWND(frame.get_handle());
    for (which, width) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        // SAFETY: the module is this exe, the window is the frame just made, and icon 1 is a number, not a pointer.
        // The icons are the window's for as long as Tin Pan runs, so nothing frees them.
        unsafe {
            let size = GetSystemMetrics(width);
            let module = GetModuleHandleW(None).map(|module| HINSTANCE(module.0)).ok();
            match LoadImageW(module, PCWSTR(std::ptr::without_provenance(1)), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
                Ok(icon) => {
                    SendMessageW(window, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize)));
                }
                Err(e) => log::warn!("The window's icon didn't load: {e}"),
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub fn set_icon(frame: &Frame) {
    match Bitmap::from_rgba(include_bytes!("../../../packaging/icon/tinpan-64.rgba"), 64, 64) {
        Some(icon) => frame.set_icon(&icon),
        None => log::warn!("The window's icon didn't load."),
    }
}

/// On macOS the icon is the app's (cargo xtask macos), not the window's.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn set_icon(_frame: &Frame) {}

pub fn main_window() -> Option<Frame> {
    MAIN.get()
}

/// Keeps track of when this window comes to the front, so focus can go back to it (after the captcha).
pub fn track_active(window: &impl WindowEvents, dialog: Option<Dialog>) {
    window.on_activate(move |event| {
        if let WindowEventData::Activate(ref data) = event
            && data.is_active()
        {
            ACTIVE.set(dialog);
        }
        event.skip(true);
    });
}

/// Brings back the Tin Pan window that was in front: Create or a form if it's still open, else the main one.
pub fn back_to_active(main: &Frame) {
    match ACTIVE.get().filter(|d| d.is_valid() && d.is_shown()) {
        Some(dialog) => {
            dialog.raise();
            dialog.set_focus();
        }
        // Coming to the front puts the focus back on the control that had it. Setting it here as well would put
        // it on the window itself, or move you off a button or box onto the song list.
        None => main.raise(),
    }
}

/// After Suno's hidden player loaded a page, which can take the focus: back to the Tin Pan window you were in.
/// When you're in another program it's left alone; a song starting mustn't pull Tin Pan over it.
pub fn back_from_player(main: &Frame) {
    if speech::tin_pan_in_front() {
        back_to_active(main);
    }
}

/// A form that has just opened joins the ones F6 goes round.
pub fn form_opened(dialog: Dialog) {
    OPEN.with_borrow_mut(|open| open.push(dialog));
}

/// The forms on screen, oldest first.
fn open_forms() -> Vec<Dialog> {
    OPEN.with_borrow_mut(|open| {
        open.retain(|d| d.is_valid());
        open.iter().filter(|d| d.is_shown()).copied().collect()
    })
}

impl App {
    /// The Create window, if it's open.
    pub(crate) fn shown_create(&self) -> Option<CreateWindow> {
        self.create.filter(|w| w.dialog.is_shown())
    }

    /// The windows on screen besides the main one: Create, then the forms that stay open.
    pub(crate) fn other_windows(&self) -> Vec<Dialog> {
        self.shown_create().map(|w| w.dialog).into_iter().chain(open_forms()).collect()
    }

    /// F6 and Shift+F6: on to the next of Tin Pan's open windows (the main one, Create, the forms that stay
    /// open), or back, as in Tin Pan 1. `from` is the window it was pressed in; None is the main window.
    pub(crate) fn next_window_from(&mut self, from: Option<*mut std::ffi::c_void>, back: bool) {
        let ring: Vec<Option<Dialog>> = std::iter::once(None).chain(self.other_windows().into_iter().map(Some)).collect();
        if ring.len() < 2 {
            speech::say_error(&t("No other window is open."));
            return;
        }
        let at = from.and_then(|h| ring.iter().position(|w| w.is_some_and(|d| d.get_handle() == h))).unwrap_or(0);
        let next = (at + if back { ring.len() - 1 } else { 1 }) % ring.len();
        match ring[next] {
            None => {
                self.frame.raise();
                self.list().set_focus();
            }
            Some(dialog) => {
                dialog.raise();
                dialog.set_focus();
                // The Create window starts on the description, as when it opens.
                if let Some(create) = self.create.filter(|w| w.dialog.get_handle() == dialog.get_handle()) {
                    create.description.set_focus();
                }
            }
        }
    }
}
