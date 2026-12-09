// The engine as an Android library: the Rust core (crates/ffi, built here with cargo for each ABI as libpyxee.so) and
// the Kotlin that talks to it (dev.pyxee.engine). The app depends on this module; nothing else touches the JNI.

plugins {
  alias(libs.plugins.android.library)
  alias(libs.plugins.kotlin.serialization)
}

/** The ABIs built: `-Ppyxee.abis=arm64-v8a` builds one (faster while working on a phone). */
val abis: List<String> =
  (providers.gradleProperty("pyxee.abis").orNull ?: "arm64-v8a,x86_64").split(',').map { it.trim() }

val rustTargets =
  mapOf(
    "arm64-v8a" to "aarch64-linux-android",
    "armeabi-v7a" to "armv7-linux-androideabi",
    "x86_64" to "x86_64-linux-android",
  )

/** API level the Rust side is linked for: the app's minSdk. */
val minApi = 26

val workspace: File = rootDir.parentFile

android {
  namespace = "dev.pyxee.engine"
  compileSdk { version = release(37) { minorApiLevel = 2 } }
  ndkVersion = libs.versions.ndk.get()
  defaultConfig {
    minSdk = minApi
    consumerProguardFiles("consumer-rules.pro")
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  sourceSets["main"].jniLibs.directories.add(layout.buildDirectory.dir("rustJniLibs").get().asFile.path)
  testOptions { unitTests.isReturnDefaultValues = true }
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

val hostTag: String =
  System.getProperty("os.name").lowercase().let {
    when {
      it.contains("windows") -> "windows-x86_64"
      it.contains("mac") -> "darwin-x86_64"
      else -> "linux-x86_64"
    }
  }

/**
 * One cargo build per ABI. Debug builds of the app use `release-quick` (optimised, no whole-program pass: decoding at
 * opt-level 0 would stutter); release builds use the shipped `release` profile.
 */
fun cargoTask(variant: String, profile: String) =
  abis.map { abi ->
    val target = rustTargets[abi] ?: error("no Rust target for ABI $abi")
    tasks.register<Exec>("cargo${variant}${abi.replace("-", "").replaceFirstChar { it.uppercase() }}") {
      group = "rust"
      description = "Builds libpyxee.so for $abi ($profile)"
      val ndk = androidComponents.sdkComponents.ndkDirectory.get().asFile
      val bin = ndk.resolve("toolchains/llvm/prebuilt/$hostTag/bin")
      val cmd = if (hostTag.startsWith("windows")) ".cmd" else ""
      val exe = if (hostTag.startsWith("windows")) ".exe" else ""
      val clangTarget = if (target.startsWith("armv7")) "armv7a-linux-androideabi" else target
      val clang = bin.resolve("$clangTarget$minApi-clang$cmd").path
      val under = target.replace('-', '_')
      workingDir = workspace
      environment("CC_$under", clang)
      environment("CXX_$under", bin.resolve("$clangTarget$minApi-clang++$cmd").path)
      environment("AR_$under", bin.resolve("llvm-ar$exe").path)
      environment("CARGO_TARGET_${under.uppercase()}_LINKER", clang)
      environment("ANDROID_NDK_HOME", ndk.path)
      commandLine("cargo", "build", "--locked", "-p", "pyxee-ffi", "--target", target, "--profile", profile)
      inputs.files(fileTree(workspace.resolve("crates")) { include("**/*.rs", "**/Cargo.toml", "**/*.c", "**/*.h", "**/build.rs") })
      inputs.file(workspace.resolve("Cargo.lock"))
      val out = layout.buildDirectory.file("rustJniLibs/$abi/libpyxee.so")
      outputs.file(out)
      val built = workspace.resolve("target/$target/$profile/libpyxee.so")
      doLast { built.copyTo(out.get().asFile, overwrite = true) }
    }
  }

val cargoDebug = cargoTask("Debug", "release-quick")
val cargoRelease = cargoTask("Release", "release")

tasks.configureEach {
  when (name) {
    "mergeDebugJniLibFolders" -> dependsOn(cargoDebug)
    "mergeReleaseJniLibFolders" -> dependsOn(cargoRelease)
  }
}

/**
 * The Kotlin half of rustls-platform-verifier must be the version its Rust half was built with. The project publishes
 * it as a Maven archive on GitHub, and the `rustls-platform-verifier-android` crate in Cargo.lock names the matching
 * version (the setup the crate documents).
 */
abstract class RustlsVerifierVersion : ValueSource<String, RustlsVerifierVersion.Params> {
  interface Params : ValueSourceParameters {
    val lockFile: RegularFileProperty
  }

  override fun obtain(): String {
    val lines = parameters.lockFile.get().asFile.readLines()
    val at = lines.indexOfFirst { it.trim() == "name = \"rustls-platform-verifier-android\"" }
    check(at >= 0) { "rustls-platform-verifier-android is not in Cargo.lock" }
    return lines
      .drop(at + 1)
      .first { it.trimStart().startsWith("version = ") }
      .substringAfter('"')
      .substringBefore('"')
  }
}

val rustlsVerifierVersion =
  providers.of(RustlsVerifierVersion::class.java) {
    parameters.lockFile.set(File(workspace, "Cargo.lock"))
  }

dependencies {
  implementation(libs.kotlinx.coroutines.android)
  api(libs.kotlinx.serialization.json)
  // The version Cargo.lock names (see above); an exact version, so every consumer of this module resolves the same.
  implementation("org.rustls:rustls-platform-verifier:${rustlsVerifierVersion.get()}")
  testImplementation(libs.junit)
  testImplementation(libs.kotlinx.coroutines.test)
}
