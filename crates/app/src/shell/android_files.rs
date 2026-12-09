//! Opens the `content://` addresses Android hands out (the songs of the media store, the documents the listener picked)
//! for `pyxee_sources::content`, through `ContentResolver.openFileDescriptor`. The call is made over JNI on whatever
//! thread asks (the engine, a scan, the cover handler): it needs no activity and never waits for the main thread. The
//! descriptor is detached from Java and owned by the returned `File`, which closes it.

use jni::objects::{JObject, JValue};
use jni::refs::Reference as _;
use jni::{JavaVM, jni_sig, jni_str};
use pyxee_sources::content::Access;
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;

/// Registers the opener with `pyxee_sources::content`. Called once from `setup`.
pub fn init() {
    if !pyxee_sources::content::set_opener(Box::new(open)) {
        log::warn!("android: a content opener was already registered");
    }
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

fn open(address: &str, access: Access) -> io::Result<File> {
    let ctx = ndk_context::android_context();
    // SAFETY: `ndk_context` holds the process's `JavaVM` pointer, set by the activity before the app's code runs.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    let fd = vm
        .attach_current_thread(|env| -> Result<i32, jni::errors::Error> {
            // SAFETY: the application context `ndk_context` keeps a global reference to for the life of the process.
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
