import javax.inject.Inject
import org.gradle.process.ExecOperations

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

extra["license"] = "GPL-3.0-only"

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
 * Builds libpyxee.so with cargo for each ABI into [outputDir], which holds exactly those ABIs: it is cleared first, so
 * an ABI built earlier never rides along. Each variant has its own task and folder (see onVariants below).
 */
abstract class CargoJniLibs @Inject constructor(private val exec: ExecOperations, private val fs: FileSystemOperations) :
  DefaultTask() {
  /** Cargo profile: `release-quick` for debug builds (optimised, no whole-program pass), `release` otherwise. */
  @get:Input abstract val profile: Property<String>
  /** Android ABI to Rust target triple. */
  @get:Input abstract val targets: MapProperty<String, String>
  @get:Input abstract val minApi: Property<Int>
  @get:Input abstract val hostTag: Property<String>
  @get:Input abstract val ndkPath: Property<String>
  @get:Internal abstract val workspace: DirectoryProperty
  @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
  @get:OutputDirectory abstract val outputDir: DirectoryProperty

  @TaskAction
  fun build() {
    val out = outputDir.get().asFile
    fs.delete { delete(out) }
    val windows = hostTag.get().startsWith("windows")
    val bin = File(ndkPath.get(), "toolchains/llvm/prebuilt/${hostTag.get()}/bin")
    val cmd = if (windows) ".cmd" else ""
    val exe = if (windows) ".exe" else ""
    val root = workspace.get().asFile
    for ((abi, target) in targets.get()) {
      val clangTarget = if (target.startsWith("armv7")) "armv7a-linux-androideabi" else target
      val clang = bin.resolve("$clangTarget${minApi.get()}-clang$cmd").path
      val under = target.replace('-', '_')
      exec.exec {
        workingDir = root
        environment("CC_$under", clang)
        environment("CXX_$under", bin.resolve("$clangTarget${minApi.get()}-clang++$cmd").path)
        environment("AR_$under", bin.resolve("llvm-ar$exe").path)
        environment("CARGO_TARGET_${under.uppercase()}_LINKER", clang)
        environment("ANDROID_NDK_HOME", ndkPath.get())
        val llvm = bin.parentFile
        if (windows) environment("PATH", bin.path + File.pathSeparator + System.getenv("PATH"))
        environment("LIBCLANG_PATH", if (windows) bin.path else llvm.resolve("lib").path)
        val sysroot = llvm.resolve("sysroot").invariantSeparatorsPath
        environment("BINDGEN_EXTRA_CLANG_ARGS", "--target=$clangTarget${minApi.get()} --sysroot=\"$sysroot\"")
        commandLine("cargo", "build", "--locked", "-p", "pyxee-ffi", "--target", target, "--profile", profile.get())
      }
      fs.copy {
        from(root.resolve("target/$target/${profile.get()}/libpyxee.so"))
        into(out.resolve(abi))
      }
    }
  }
}

androidComponents.onVariants { variant ->
  // The script's values under other names: inside the task's configuration, `minApi` and the rest are its properties.
  val api = minApi
  val host = hostTag
  val root = workspace
  val task =
    tasks.register<CargoJniLibs>("cargo${variant.name.replaceFirstChar { it.uppercase() }}") {
      group = "rust"
      description = "Builds libpyxee.so for ${abis.joinToString()} (${variant.name})"
      profile.set(if (variant.buildType == "debug") "release-quick" else "release")
      targets.set(abis.associateWith { rustTargets[it] ?: error("no Rust target for ABI $it") })
      minApi.set(api)
      hostTag.set(host)
      ndkPath.set(androidComponents.sdkComponents.ndkDirectory.map { it.asFile.path })
      workspace.set(root)
      sources.from(
        fileTree(root.resolve("crates")) {
          include("**/*.rs", "**/ejs/*.js", "**/Cargo.toml", "**/*.c", "**/*.h", "**/build.rs")
        },
        root.resolve("Cargo.lock"),
        root.resolve("Cargo.toml"),
      )
      outputDir.set(layout.buildDirectory.dir("rustJniLibs/${variant.name}"))
    }
  variant.sources.jniLibs?.addGeneratedSourceDirectory(task, CargoJniLibs::outputDir)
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
