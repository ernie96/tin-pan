use embed_manifest::manifest::{ActiveCodePage, DpiAwareness, Setting, SupportedOS::*};
use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // prism, built static for background speech, leaves its Orca backend's libraries (glibmm and giomm, over
    // D-Bus) to the final link. Without them installed, prism builds without that backend and needs nothing.
    // On macOS its VoiceOver and speech backends need Apple's frameworks, which its static build leaves likewise.
    if std::env::var("TARGET").unwrap_or_default().contains("apple-darwin") && std::env::var_os("CARGO_FEATURE_BACKGROUND_SPEECH").is_some() {
        for framework in ["AVFoundation", "AppKit", "Foundation", "IOKit"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
    if std::env::var("TARGET").unwrap_or_default().contains("linux") && std::env::var_os("CARGO_FEATURE_BACKGROUND_SPEECH").is_some() {
        for library in ["giomm-2.68", "glibmm-2.68"] {
            if let Err(e) = pkg_config::Config::new().atleast_version("2.68").probe(library) {
                println!("cargo:warning=No {library}, so speech can't reach Orca while Tin Pan is in the background: {e}");
            }
        }
    }
    if std::env::var("TARGET").unwrap_or_default().contains("windows") {
        // Common Controls 6 (themed, and what screen readers expect), per-monitor DPI, long paths. Not the UTF-8
        // code page, which embed-manifest sets by itself: with it, Windows' text boxes break lines inside Ukrainian
        // words. Nothing here needs it: wxDragon and prism are given UTF-8 and turn it into Windows' own text.
        let manifest = new_manifest("TinPan")
            .supported_os(Windows7..=Windows10)
            .active_code_page(ActiveCodePage::Legacy)
            .dpi_awareness(DpiAwareness::PerMonitorV2)
            .long_path_aware(Setting::Enabled);
        if let Err(e) = embed_manifest(manifest) {
            println!("cargo:warning=Couldn't embed the Windows manifest: {e}");
        }
        println!("cargo:rerun-if-changed=../../packaging/icon/tinpan.ico");
        if let Err(e) = embed_icon() {
            println!("cargo:warning=Couldn't embed the icon: {e}");
        }
    }
}

/// Gives the exe its icon: the .ico file as a compiled resource file (.res), which the linker takes as it is. That's
/// 32 bytes to say what kind of file it is, each picture as a resource of its own, then the list of them, number 1.
fn embed_icon() -> std::io::Result<()> {
    const ICON: u16 = 3;
    const ICON_LIST: u16 = 14;
    // The .ico file's header, and what it says of each picture.
    const HEADER: usize = 6;
    const ENTRY: usize = 16;

    fn add(res: &mut Vec<u8>, kind: u16, number: u16, data: &[u8]) {
        res.extend((data.len() as u32).to_le_bytes());
        res.extend(32_u32.to_le_bytes());
        for id in [kind, number] {
            res.extend(0xFFFF_u16.to_le_bytes());
            res.extend(id.to_le_bytes());
        }
        // Data version, memory flags (movable, discardable), language, version, characteristics.
        res.extend(0_u32.to_le_bytes());
        res.extend(0x1010_u16.to_le_bytes());
        res.extend(0_u16.to_le_bytes());
        res.extend([0; 8]);
        res.extend(data);
        res.resize(res.len().next_multiple_of(4), 0);
    }

    let ico = std::fs::read("../../packaging/icon/tinpan.ico")?;
    let mut res = Vec::new();
    add(&mut res, 0, 0, &[]);
    let mut list = ico[..HEADER].to_vec();
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    for number in 1..=count {
        let entry = &ico[HEADER + ENTRY * usize::from(number - 1)..][..ENTRY];
        let at = |i: usize| u32::from_le_bytes([entry[i], entry[i + 1], entry[i + 2], entry[i + 3]]) as usize;
        add(&mut res, ICON, number, &ico[at(12)..][..at(8)]);
        // The list has the picture's number where the file has its place.
        list.extend(&entry[..12]);
        list.extend(number.to_le_bytes());
    }
    add(&mut res, ICON_LIST, 1, &list);
    let file = std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap_or_default()).join("icon.res");
    std::fs::write(&file, res)?;
    println!("cargo:rustc-link-arg-bins={}", file.display());
    Ok(())
}
