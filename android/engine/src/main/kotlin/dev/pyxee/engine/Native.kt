package dev.pyxee.engine

import android.content.Context

/**
 * The JNI face of `libpyxee.so` (crates/ffi). Use [Engine]; this is the raw boundary: JSON strings in and out.
 */
internal object Native {
  init {
    System.loadLibrary("pyxee")
  }

  /** Hands Rust the JVM and the application context. Once per process, before anything else. */
  @JvmStatic external fun init(context: Context)

  /** Starts the engine (once per process; later calls change nothing). Answers `{"ok":null}` or `{"err":..}`. */
  @JvmStatic external fun start(configJson: String): String

  /** Runs a call by name. Blocks on the network or the disk: never on the main thread. */
  @JvmStatic external fun call(method: String, argumentsJson: String): String

  /** The next event, waiting up to [timeoutMs]; null when none came. */
  @JvmStatic external fun nextEvent(timeoutMs: Int): String?
}
