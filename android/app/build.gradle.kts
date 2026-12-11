plugins {
    id("com.android.application")
}

val gpuiSource = providers.gradleProperty("gpuiMobileSource").orNull
    ?: error("Pass -PgpuiMobileSource=<gpui-mobile checkout>; see android/README.md")

android {
    namespace = "io.github.nandaje.wngpnodestudio"
    compileSdk = 34
    ndkVersion = "26.1.10909125"

    defaultConfig {
        applicationId = "io.github.nandaje.wngpnodestudio"
        minSdk = 26
        targetSdk = 34
        versionCode = 1
        versionName = "0.1.3-alpha.1"
        ndk { abiFilters += "arm64-v8a" }
    }

    sourceSets.getByName("main") {
        java.srcDir(File(gpuiSource, "src/android/java"))
        jniLibs.srcDir(file("build/rust"))
    }
}

dependencies {
    implementation("androidx.core:core:1.12.0")
    implementation("androidx.core:core-splashscreen:1.0.1")
    constraints {
        implementation("androidx.collection:collection:1.1.0")
    }
}
