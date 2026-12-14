//! The Android app's way in: land.melendez.tinpan.Core's native methods.

use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JObject, JString};

/// Core.init(context): Android checks Suno's certificates itself, and has to be handed the app to do it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_land_melendez_tinpan_Core_init<'caller>(mut env: EnvUnowned<'caller>, _class: JClass<'caller>, context: JObject<'caller>) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context)).resolve::<ThrowRuntimeExAndDefault>()
}

/// Core.request(json): see the crate's `request`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_land_melendez_tinpan_Core_request<'caller>(mut env: EnvUnowned<'caller>, _class: JClass<'caller>, json: JString<'caller>) -> JString<'caller> {
    env.with_env(|env| -> Result<_, jni::errors::Error> { JString::from_str(env, crate::request(&json.to_string())) }).resolve::<ThrowRuntimeExAndDefault>()
}

/// Core.events(waitMs): see the crate's `events`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_land_melendez_tinpan_Core_events<'caller>(mut env: EnvUnowned<'caller>, _class: JClass<'caller>, wait_ms: jni::sys::jint) -> JString<'caller> {
    let events = crate::events(u64::try_from(wait_ms).unwrap_or(0));
    env.with_env(|env| -> Result<_, jni::errors::Error> { JString::from_str(env, events) }).resolve::<ThrowRuntimeExAndDefault>()
}
