plugins {
  alias(libs.plugins.android.application)
  alias(libs.plugins.compose.compiler)
  alias(libs.plugins.kotlin.serialization)
}

android {
  namespace = "dev.pyxee.app"
  compileSdk { version = release(37) { minorApiLevel = 2 } }
  defaultConfig {
    applicationId = "dev.pyxee.app"
    minSdk = 26
    targetSdk = 37
    versionCode = 1
    versionName = "0.0.0-proto"
    // The ABIs the engine is built for (engine/build.gradle.kts): native code of other ABIs that libraries bring would
    // only add size, with no engine beside it to run.
    ndk {
      abiFilters +=
        (providers.gradleProperty("pyxee.abis").orNull ?: "arm64-v8a,x86_64").split(',').map { it.trim() }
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
      // The bake-off measures a release build; it is signed with the debug key only on this machine.
      signingConfig = signingConfigs.getByName("debug")
    }
    // A release build (R8, no debugger) that installs as the debug app: what performance is measured on, on a phone
    // that may also have a real release installed.
    create("benchmark") {
      initWith(getByName("release"))
      applicationIdSuffix = ".debug"
      matchingFallbacks += "release"
    }
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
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
