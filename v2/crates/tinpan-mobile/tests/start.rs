//! What the phone apps ask for first. Apart from the other tests, in a process of its own: it changes the language,
//! which is the whole process's, and the others compare texts while it runs.

use serde_json::{Value, json};

#[test]
fn start_gives_the_texts_and_the_menu_in_the_language_asked_for() {
    let request = json!({ "op": "start", "language": "es", "system_language": "en" });
    let reply: Value = serde_json::from_str(&tinpan_mobile::request(&request.to_string())).unwrap();
    let texts = reply["texts"].as_object().unwrap();
    assert!(texts.values().all(|text| text.as_str().is_some_and(|s| !s.is_empty() && !s.contains('_'))));
    assert_ne!(texts["sign_out"], "Sign out", "Spanish was asked for");
    let menu = reply["menu"].as_array().unwrap();
    assert!(menu.iter().all(|e| e["label"].as_str().is_some_and(|s| !s.is_empty() && !s.contains('_') && !s.ends_with('.')) && e["request"]["op"].is_string()));
}
