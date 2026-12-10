plugins { id("com.android.application") }

android {
    namespace = "io.github.devalisina.pinarium.sample"
    compileSdk = 35
    defaultConfig {
        applicationId = "io.github.devalisina.pinarium.sample"
        minSdk = 23
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
}
dependencies { implementation(project(":pinarium")) }
