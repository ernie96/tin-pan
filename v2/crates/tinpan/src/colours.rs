//! Light or dark colours (Settings, General). macOS and Linux programs follow the system by themselves; on Windows
//! the toolkit does only when it's asked to, before the first window is made.

use wxdragon::app::set_appearance;
use wxdragon::appearance::{Appearance, AppearanceResult};

/// The config's word for each choice, and its name.
pub const CHOICES: [(&str, &str); 3] = [("", "Same as the system"), ("Light", "Light"), ("Dark", "Dark")];

/// Uses the chosen colours for every window made from now on.
pub fn apply(chosen: &str) {
    // High contrast has colours of its own, which the toolkit's dark ones would replace.
    if high_contrast() {
        return;
    }
    let colours = match chosen {
        "Light" => Appearance::Light,
        "Dark" => Appearance::Dark,
        _ if cfg!(not(windows)) => return,
        // What Windows says now, until the next start: the toolkit changes only some of a window's parts when
        // Windows' own setting changes under it.
        _ => {
            set_appearance(Appearance::System);
            if wxdragon::appearance::is_system_dark_mode() { Appearance::Dark } else { Appearance::Light }
        }
    };
    if set_appearance(colours) != AppearanceResult::Ok {
        log::warn!("The {colours:?} colours couldn't be used");
    }
}

#[cfg(windows)]
fn high_contrast() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};
    let mut found = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: Windows fills in the structure, whose size it's told twice.
    let asked = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, found.cbSize, Some((&raw mut found).cast()), Default::default()) };
    asked.is_ok() && found.dwFlags.contains(HCF_HIGHCONTRASTON)
}

#[cfg(not(windows))]
fn high_contrast() -> bool {
    false
}
