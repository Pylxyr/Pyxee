import java.util.Properties

plugins {
  alias(libs.plugins.android.application)
  alias(libs.plugins.compose.compiler)
  alias(libs.plugins.kotlin.serialization)
}

/** The ABIs the engine is built for: `-Ppyxee.abis=arm64-v8a` builds one (faster while working on a phone). */
val abis: List<String> =
  (providers.gradleProperty("pyxee.abis").orNull ?: "arm64-v8a,x86_64").split(',').map { it.trim() }
val splitAbis: Boolean = providers.gradleProperty("pyxee.splitAbis").orNull == "true"

/** The app's version: version.properties, which scripts/bump_version.py writes together with every other version file. */
val versionProps = Properties().apply { rootProject.file("version.properties").inputStream().use { load(it) } }

extra["license"] = "GPL-3.0-only"

android {
  namespace = "dev.pyxee.app"
  compileSdk { version = release(37) { minorApiLevel = 2 } }
  defaultConfig {
    applicationId = "dev.pyxee.app"
    minSdk = 26
    targetSdk = 37
    // versionCode rises with every release (bump_version.py derives it from the version). CI passes its run number for
    // dev builds (android-dev.yml), so each dev build updates the last one in place.
    versionCode = providers.gradleProperty("pyxee.versionCode").orNull?.toInt() ?: versionProps.getProperty("versionCode").toInt()
    versionName = versionProps.getProperty("versionName")
    // The ABIs the engine is built for (engine/build.gradle.kts): native code of other ABIs that libraries bring would
    // only add size, with no engine beside it to run. With `-Ppyxee.splitAbis=true` the ABI splits below choose them
    // instead (Gradle refuses both at once).
    if (!splitAbis) ndk { abiFilters += abis }
  }
  // One APK per ABI and a universal one, so a phone downloads only its own native code.
  splits {
    abi {
      isEnable = splitAbis
      reset()
      include(*abis.toTypedArray())
      isUniversalApk = true
    }
  }
  // The release key from the environment (the PYXEE_ANDROID_* secrets, scripts/android/release-key.sh --export): a
  // build signed with it installs over the last one. It is never in the repository.
  val releaseKey = System.getenv("PYXEE_ANDROID_KEYSTORE")?.takeIf { File(it).isFile }
  signingConfigs {
    if (releaseKey != null) {
      create("ci") {
        storeFile = File(releaseKey)
        storePassword = System.getenv("PYXEE_ANDROID_KEYSTORE_PASSWORD")
        keyAlias = System.getenv("PYXEE_ANDROID_KEY_ALIAS") ?: "pyxee"
        keyPassword = System.getenv("PYXEE_ANDROID_KEY_PASSWORD")
      }
    }
  }
  buildTypes {
    debug {
      // A debug build installs beside a release one and can never overwrite it.
      applicationIdSuffix = ".debug"
    }
    release {
      isMinifyEnabled = true
      isShrinkResources = true
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
      // The release key when the environment has it (a release job always does: android-build.yml refuses to go on
      // without it). Without it, the debug key, so a release build still installs on this machine but can never be
      // taken for, or update, a real release.
      signingConfig = signingConfigs.findByName("ci") ?: signingConfigs.getByName("debug")
    }
    // A release build (R8, no debugger) that installs as the debug app: what performance is measured on, on a phone
    // that may also have a real release installed.
    create("benchmark") {
      initWith(getByName("release"))
      applicationIdSuffix = ".debug"
      matchingFallbacks += "release"
      // Installs over a debug build, so it keeps the debug key even where the release key is set.
      signingConfig = signingConfigs.getByName("debug")
    }
    // The dev release people install to try the app: everything a release is (R8, resource shrinking, the Rust engine
    // with whole-program optimisation), beside both a release and a debug install, and signed with the release key
    // when CI has it.
    create("dev") {
      initWith(getByName("release"))
      applicationIdSuffix = ".dev"
      versionNameSuffix = "-dev"
      matchingFallbacks += "release"
      signingConfig = signingConfigs.findByName("ci") ?: signingConfigs.getByName("debug")
    }
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  sourceSets.getByName("main").assets.srcDir(rootProject.file("../crates/app/licenses"))
  buildFeatures { compose = true }
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

dependencies {
  implementation(project(":engine"))
  implementation(platform(libs.androidx.compose.bom))
  implementation(libs.androidx.core.ktx)
  implementation(libs.androidx.activity.compose)
  implementation(libs.androidx.lifecycle.runtime.compose)
  implementation(libs.androidx.media3.session)
  implementation(libs.androidx.media3.common)
  implementation(libs.androidx.lifecycle.viewmodel.compose)
  implementation(libs.androidx.lifecycle.viewmodel.navigation3)
  implementation(libs.androidx.navigation3.runtime)
  implementation(libs.androidx.navigation3.ui)
  implementation(libs.androidx.navigationevent.compose)
  implementation(libs.kotlinx.serialization.json)
  implementation(libs.androidx.compose.ui)
  implementation(libs.androidx.compose.ui.graphics)
  implementation(libs.androidx.compose.material3)
  implementation(libs.androidx.compose.ui.tooling.preview)
  implementation(libs.androidx.profileinstaller)
  implementation(libs.coil.compose)
  implementation(libs.coil.network.okhttp)
  debugImplementation(libs.androidx.compose.ui.tooling)
  testImplementation(libs.junit)
}
