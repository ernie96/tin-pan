//! The iOS app's way in: three C functions the Swift side calls (TinPan-Bridging-Header.h). Text goes in and out as
//! UTF-8, nul-terminated; what Tin Pan hands back is freed with `tinpan_free`.

use std::ffi::{CStr, CString, c_char};

fn hand_back(text: String) -> *mut c_char {
    // A nul inside the JSON can't happen (serde escapes it); were it there, an empty answer goes back instead.
    CString::new(text).unwrap_or_default().into_raw()
}

/// See the crate's `request`. `json` is borrowed; the answer is the caller's, to free with `tinpan_free`.
///
/// # Safety
/// `json` must be a valid, nul-terminated UTF-8 string, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinpan_request(json: *const c_char) -> *mut c_char {
    let asked = if json.is_null() { String::new() } else { unsafe { CStr::from_ptr(json) }.to_string_lossy().into_owned() };
    hand_back(crate::request(&asked))
}

/// See the crate's `events`: waits up to `wait_ms` for what happened, as a JSON array.
#[unsafe(no_mangle)]
pub extern "C" fn tinpan_events(wait_ms: u64) -> *mut c_char {
    hand_back(crate::events(wait_ms))
}

/// Frees what `tinpan_request` or `tinpan_events` handed back.
///
/// # Safety
/// `text` must have come from one of them, and not been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinpan_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}
