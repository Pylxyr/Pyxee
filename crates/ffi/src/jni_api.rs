//! The JNI face of the library: the native methods of `dev.pyxee.engine.Native`, and what Rust needs from Android
//! itself (the JVM and the application context, and opening `content://` addresses through the `ContentResolver`).

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::refs::Reference as _;
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
use pyxee_sources::content::Access;
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::time::Duration;

/// The steps of `init`: the Android context, the certificate check, the content opener. A step that failed is tried
/// again by the next `init` (the app calls it again after an error); one that worked is never run twice.
static INIT: crate::once_each::OnceEach<3> = crate::once_each::OnceEach::new();

fn init(env: &mut Env, context: &JObject) -> Result<(), jni::errors::Error> {
    INIT.run(|step| match step {
        0 => {
            let vm = env.get_java_vm()?;
            // The application context lives as long as the process; its global reference is never released.
            let global = env.new_global_ref(context)?;
            // SAFETY: a valid `JavaVM` and a global reference to the application context, set once per process
            // (`INIT` runs this step until it has worked, then never again) before anything reads them (cpal's audio
            // output, the content opener).
            unsafe {
                ndk_context::initialize_android_context(
                    vm.get_raw().cast(),
                    global.into_raw().cast(),
                );
            }
            Ok(())
        }
        1 => {
            // SAFETY: the context outlives this call: the global reference made in step 0 keeps it.
            let local = unsafe { JObject::from_raw(env, context.as_raw()) };
            rustls_platform_verifier::android::init_with_env(env, local)
        }
        _ => {
            if !pyxee_sources::content::set_opener(Box::new(open_content)) {
                log::warn!("android: a content opener was already registered");
            }
            Ok(())
        }
    })
}

/// `Native.init(context)`: called once, by the `Application`, before anything else.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_pyxee_engine_Native_init<'c>(
    mut env: EnvUnowned<'c>,
    _class: JClass<'c>,
    context: JObject<'c>,
) {
    env.with_env(|env| init(env, &context))
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// `Native.start(configJson): String`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_pyxee_engine_Native_start<'c>(
    mut env: EnvUnowned<'c>,
    _class: JClass<'c>,
    config: JString<'c>,
) -> JString<'c> {
    env.with_env(|env| {
        let config = config.try_to_string(env)?;
        let answer = match crate::start(&config) {
            Ok(()) => r#"{"ok":null}"#.to_string(),
            Err(message) => {
                serde_json::json!({ "err": { "kind": "arguments", "message": message } })
                    .to_string()
            }
        };
        JString::from_str(env, answer)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `Native.call(method, argumentsJson): String`. Blocks: never on the main thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_pyxee_engine_Native_call<'c>(
    mut env: EnvUnowned<'c>,
    _class: JClass<'c>,
    method: JString<'c>,
    arguments: JString<'c>,
) -> JString<'c> {
    env.with_env(|env| {
        let method = method.try_to_string(env)?;
        let arguments = arguments.try_to_string(env)?;
        JString::from_str(env, crate::call(&method, &arguments))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `Native.nextEvent(timeoutMs): String?`: null when none came within the timeout.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_pyxee_engine_Native_nextEvent<'c>(
    mut env: EnvUnowned<'c>,
    _class: JClass<'c>,
    timeout_ms: i32,
) -> JString<'c> {
    env.with_env(|env| -> Result<JString<'c>, jni::errors::Error> {
        let timeout = Duration::from_millis(u64::try_from(timeout_ms).unwrap_or(0));
        match crate::next_event(timeout) {
            Some(json) => JString::from_str(env, json),
            None => Ok(JString::default()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// The `java.io` exception Java threw, as the error a Rust caller can act on: gone, refused, or something else.
fn java_error(e: jni::errors::Error) -> io::Error {
    match e {
        jni::errors::Error::CaughtJavaException { name, msg, .. } => {
            let kind = if name.ends_with("FileNotFoundException") {
                io::ErrorKind::NotFound
            } else if name.ends_with("SecurityException") {
                io::ErrorKind::PermissionDenied
            } else {
                io::ErrorKind::Other
            };
            io::Error::new(kind, format!("{name}: {msg}"))
        }
        other => io::Error::other(other.to_string()),
    }
}

/// Opens a `content://` address through `ContentResolver.openFileDescriptor`, on whatever thread asks (the engine, a
/// scan): it needs no activity and never waits for the main thread. The descriptor is detached from Java and owned by
/// the returned `File`, which closes it.
fn open_content(address: &str, access: Access) -> io::Result<File> {
    let ctx = ndk_context::android_context();
    // SAFETY: `init` stored the process's `JavaVM` pointer before registering this opener.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    let fd = vm
        .attach_current_thread(|env| -> Result<i32, jni::errors::Error> {
            // SAFETY: the application context `init` keeps a global reference to for the life of the process.
            let context = unsafe { JObject::from_raw(env, ctx.context().cast()) };
            let resolver = env
                .call_method(
                    &context,
                    jni_str!("getContentResolver"),
                    jni_sig!(() -> android.content.ContentResolver),
                    &[],
                )?
                .l()?;
            let text = env.new_string(address)?;
            let uri = env
                .call_static_method(
                    jni_str!("android/net/Uri"),
                    jni_str!("parse"),
                    jni_sig!((java.lang.String) -> android.net.Uri),
                    &[JValue::Object(&text)],
                )?
                .l()?;
            // "wt": write from the start, cutting off what was there (a document chosen to save a playlist over).
            let mode = env.new_string(match access {
                Access::Read => "r",
                Access::Write => "wt",
            })?;
            let pfd = env
                .call_method(
                    &resolver,
                    jni_str!("openFileDescriptor"),
                    jni_sig!((android.net.Uri, java.lang.String) -> android.os.ParcelFileDescriptor),
                    &[JValue::Object(&uri), JValue::Object(&mode)],
                )?
                .l()?;
            if pfd.is_null() {
                return Err(jni::errors::Error::NullPtr("openFileDescriptor"));
            }
            env.call_method(&pfd, jni_str!("detachFd"), jni_sig!(() -> jint), &[])?
                .i()
        })
        .map_err(java_error)?;
    if fd < 0 {
        return Err(io::Error::other("the system gave no file descriptor"));
    }
    // SAFETY: `detachFd` hands over ownership of a valid, open descriptor that nothing else will close.
    Ok(unsafe { File::from_raw_fd(fd) })
}
