//! What Tin Pan says. While Tin Pan is the window in front, a live region carries it, so the screen
//! reader reads it in its own voice and order; when it isn't, it goes straight to the screen reader
//! through prism, since a live region in a background window goes unheard. Only a screen reader that is
//! running is used: with none, Tin Pan says nothing aloud, rather than talking in the system's own voice
//! to someone who doesn't use one. Every message still goes into the history.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use live_region::Priority;
use tinpan_core::i18n::t;
use wxdragon::prelude::*;

/// The speech levels, as Settings keeps them (Tin Pan 1's values).
pub const EVERYTHING: &str = "Everything";
pub const ASKED_FOR: &str = "AskedFor";
pub const ERRORS_ONLY: &str = "ErrorsOnly";

/// Messages kept for Ctrl+Shift+R, as many as Tin Pan 1 keeps.
const HISTORY_SIZE: usize = 100;

thread_local! {
    static LABEL: Cell<Option<StaticText>> = const { Cell::new(None) };
    static LAST: RefCell<Option<String>> = const { RefCell::new(None) };
    static HISTORY: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
    /// Settings, Tin Pan speaks: 0 everything, 1 what you ask for and errors, 2 only errors.
    static LEVEL: Cell<u8> = const { Cell::new(0) };
}

/// The speech level from Settings: Everything, AskedFor or ErrorsOnly, as Tin Pan 1 keeps it.
pub fn set_level(level: &str) {
    LEVEL.set(match level {
        ASKED_FOR => 1,
        ERRORS_ONLY => 2,
        _ => 0,
    });
}

/// Says something whatever the speech level: errors, and what you ask to hear (F1's help, F2's credits, the
/// audio output), as "Only errors and what I ask to hear" in Settings promises.
pub fn say_error(text: &str) {
    announce(text, Priority::High, true);
}

/// Makes the hidden live-region label. Call once, on the window's thread, after the window is built.
pub fn init(parent: &impl WxWidget) {
    let label = StaticText::builder(parent).with_label("").with_size(Size::new(0, 0)).build();
    label.show(false);
    live_region::set_live_region(&label);
    LABEL.set(Some(label));
    #[cfg(all(any(windows, target_os = "macos", target_os = "linux"), feature = "background-speech"))]
    background::init();
}

/// Says something the user just asked for, cutting off whatever is being said.
pub fn say(text: &str) {
    announce(text, Priority::High, LEVEL.get() < 2);
}

/// Says something that happened by itself (a song ended, a load finished), after what is being said.
pub fn say_quietly(text: &str) {
    announce(text, Priority::Medium, LEVEL.get() == 0);
}

/// Puts something in the message history, for Ctrl+R and Ctrl+Shift+R, without saying it.
pub fn note(text: &str) {
    announce(text, Priority::Medium, false);
}

/// Whether a Tin Pan window is the one in front (true when that can't be told), so an update offer doesn't
/// pop up behind the program the user is working in.
pub fn tin_pan_in_front() -> bool {
    #[cfg(all(any(windows, target_os = "macos", target_os = "linux"), feature = "background-speech"))]
    return background::tin_pan_in_front();
    #[allow(unreachable_code)]
    true
}

/// What speech goes through, for About: the screen reader prism found, as Tin Pan 1 names it.
pub fn output_name() -> String {
    #[cfg(all(any(windows, target_os = "macos", target_os = "linux"), feature = "background-speech"))]
    if let Some(name) = background::name() {
        let lower = name.to_lowercase();
        return if lower.contains("sapi") || lower.contains("onecore") { t("Windows speech") } else { name };
    }
    t("your screen reader")
}

/// Ctrl+R: says the last message again.
pub fn repeat_last() {
    let last = LAST.with_borrow(Clone::clone).unwrap_or_else(|| t("Nothing said yet."));
    speak(&last, Priority::High);
}

/// Ctrl+Shift+R: every message so far, newest first, each with its time.
pub fn history() -> Vec<String> {
    HISTORY.with_borrow(|h| h.iter().cloned().collect())
}

/// Every message goes into the history and Ctrl+R; `speak_it` says whether the speech level lets it be heard.
fn announce(text: &str, priority: Priority, speak_it: bool) {
    if text.trim().is_empty() {
        return;
    }
    LAST.set(Some(text.to_string()));
    HISTORY.with_borrow_mut(|h| {
        h.push_front(format!("{} {text}", chrono::Local::now().format("%H:%M")));
        h.truncate(HISTORY_SIZE);
    });
    if speak_it {
        speak(text, priority);
    }
}

fn speak(text: &str, priority: Priority) {
    // Nothing is said while windows are only being looked at.
    #[cfg(debug_assertions)]
    if crate::gallery::scene().is_some() {
        return;
    }
    #[cfg(all(any(windows, target_os = "macos", target_os = "linux"), feature = "background-speech"))]
    if !background::tin_pan_in_front() {
        background::speak(text, priority == Priority::High);
        return;
    }
    if let Some(label) = LABEL.get() {
        live_region::announce_with_priority(label, text, priority);
    }
}

#[cfg(all(any(windows, target_os = "macos", target_os = "linux"), feature = "background-speech"))]
mod background {
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    use prismer::{Backend, BackendId, Prism};

    /// The screen readers background speech may use. The system voices prism also offers (SAPI, OneCore,
    /// speech-dispatcher, AVSpeech, Spiel) are left out on purpose.
    const SCREEN_READERS: [BackendId; 12] = [
        BackendId::NVDA,
        BackendId::JAWS,
        BackendId::ZDSR,
        BackendId::SYSTEM_ACCESS,
        BackendId::ZOOM_TEXT,
        BackendId::PC_TALKER,
        BackendId::SENSE_READER,
        BackendId::BOY_PC_READER,
        BackendId::WINDOW_EYES,
        BackendId::UIA,
        BackendId::VOICE_OVER,
        BackendId::ORCA,
    ];

    /// With no screen reader found, how long before looking again, so one started after Tin Pan is used.
    const LOOK_AGAIN: Duration = Duration::from_secs(60);

    thread_local! {
        // Prism is only used from the window's thread, and a backend isn't Send. A backend borrows its
        // context; leaking the context once lets the backend be kept rather than rebuilt for every line.
        static PRISM: Option<&'static Prism> = Prism::new().ok().map(|prism| &*Box::leak(Box::new(prism)));
        static BACKEND: RefCell<(Option<Backend<'static>>, Option<Instant>)> = const { RefCell::new((None, None)) };
    }

    /// The highest-priority screen reader that starts, as prism's own create_best picks, among screen readers only.
    fn find(prism: &'static Prism) -> Option<Backend<'static>> {
        let mut ids: Vec<BackendId> = SCREEN_READERS.into_iter().filter(|id| prism.backend_exists(*id)).collect();
        ids.sort_by_key(|id| std::cmp::Reverse(prism.backend_priority(*id)));
        let start = |id: BackendId| {
            let backend = prism.create(id).ok()?;
            backend.initialize().ok()?;
            Some(backend)
        };
        let found = ids.into_iter().find_map(start);
        // Linda, NVDA for Linux, answers Orca's PresentMessage, so prism's Orca backend reaches it too. An older
        // Orca can't be spoken to directly, nor can Linda with that service turned off (LINDA_SPEAK_SERVICE=off);
        // their users hear Tin Pan through speech-dispatcher instead, but only while one of them is running.
        #[cfg(target_os = "linux")]
        if found.is_none() && linux_reader_running() && prism.backend_exists(BackendId::SPEECH_DISPATCHER) {
            return start(BackendId::SPEECH_DISPATCHER);
        }
        found
    }

    /// Whether Orca or Linda is running for this user. Orca runs as its own script (orca, or .orca-wrapped
    /// under Nix); Linda as Python with linda.py, as its launcher starts it.
    #[cfg(target_os = "linux")]
    fn linux_reader_running() -> bool {
        let Ok(entries) = std::fs::read_dir("/proc") else { return false };
        entries.flatten().any(|entry| {
            let comm = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
            let cmdline = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
            super::is_linux_reader(&comm, &cmdline)
        })
    }

    /// Runs `use_it` with the screen reader, looking for one first if there's none and it's time to look.
    fn with_backend<R>(use_it: impl FnOnce(&Backend<'static>) -> R) -> Option<R> {
        BACKEND.with_borrow_mut(|(backend, looked)| {
            if backend.is_none() && looked.is_none_or(|at| at.elapsed() >= LOOK_AGAIN) {
                *looked = Some(Instant::now());
                *backend = PRISM.with(|p| p.and_then(find));
                if let Some(found) = backend.as_ref() {
                    log::info!("Background speech goes through {}", found.name());
                }
            }
            backend.as_ref().map(use_it)
        })
    }

    pub fn init() {
        with_backend(|_| ());
    }

    pub fn name() -> Option<String> {
        with_backend(Backend::name).filter(|n| !n.is_empty())
    }

    pub fn speak(text: &str, interrupt: bool) {
        with_backend(|backend| {
            let _ = backend.speak(text, interrupt);
        });
    }

    /// Whether one of Tin Pan's windows is the active one; Orca and Linda read its announcements then.
    #[cfg(target_os = "linux")]
    pub fn tin_pan_in_front() -> bool {
        use std::ffi::{c_int, c_void};
        #[repr(C)]
        struct GList {
            data: *mut c_void,
            next: *mut GList,
            prev: *mut GList,
        }
        #[link(name = "gtk-3")]
        unsafe extern "C" {
            fn gtk_window_list_toplevels() -> *mut GList;
            fn gtk_window_is_active(window: *mut c_void) -> c_int;
        }
        #[link(name = "glib-2.0")]
        unsafe extern "C" {
            fn g_list_free(list: *mut GList);
        }
        // SAFETY: GTK's own list of this process's top-level windows, read and freed on the main thread.
        unsafe {
            let list = gtk_window_list_toplevels();
            let mut item = list;
            let mut active = false;
            while !item.is_null() {
                active |= gtk_window_is_active((*item).data) != 0;
                item = (*item).next;
            }
            g_list_free(list);
            active
        }
    }

    /// Whether Tin Pan is the app in front; VoiceOver reads its announcements then.
    #[cfg(target_os = "macos")]
    pub fn tin_pan_in_front() -> bool {
        use objc::runtime::{BOOL, NO, Object};
        use objc::{class, msg_send, sel, sel_impl};
        // SAFETY: NSApplication's own getters, on the main thread, where speech always runs.
        unsafe {
            let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
            let active: BOOL = msg_send![app, isActive];
            active != NO
        }
    }

    /// Whether the window in front belongs to Tin Pan (the main window or one of its dialogs).
    #[cfg(windows)]
    pub fn tin_pan_in_front() -> bool {
        use windows::Win32::System::Threading::GetCurrentProcessId;
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        let mut process = 0;
        // SAFETY: plain Win32 queries; process is a valid out pointer.
        unsafe {
            let front = GetForegroundWindow();
            if front.is_invalid() {
                return false;
            }
            GetWindowThreadProcessId(front, Some(&raw mut process));
            process == GetCurrentProcessId()
        }
    }
}

/// Whether a process, by its /proc comm and cmdline, is Orca or Linda. Orca runs as its own script (orca, or
/// .orca-wrapped under Nix); Linda as Python with linda.py, as its launcher starts it.
#[cfg(any(target_os = "linux", test))]
fn is_linux_reader(comm: &str, cmdline: &[u8]) -> bool {
    const ENDINGS: [&[u8]; 3] = [b"/orca", b"/.orca-wrapped", b"/linda.py"];
    comm.trim() == "orca"
        || cmdline.split(|b| *b == 0).take(5).any(|arg| arg == b"orca" || ENDINGS.iter().any(|end| arg.ends_with(end)))
}

#[cfg(test)]
mod tests {
    use super::is_linux_reader;

    #[test]
    fn orca_and_linda_processes_are_recognised() {
        assert!(is_linux_reader("orca\n", b""));
        assert!(is_linux_reader("python3", b"/usr/bin/python3\0/usr/bin/orca\0--replace\0"));
        assert!(is_linux_reader(".orca-wrapped", b"/nix/store/x-orca/bin/.orca-wrapped\0"));
        assert!(is_linux_reader("python3.13", b"/usr/bin/python3.13\0-I\0-B\0/usr/share/linda/source/linda.py\0"));
        assert!(!is_linux_reader("python3", b"/usr/bin/python3\0/home/me/orchestra.py\0"));
        assert!(!is_linux_reader("tinpan", b"/opt/TinPan/tinpan\0"));
    }
}
