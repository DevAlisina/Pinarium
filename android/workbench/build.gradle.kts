plugins { id("com.android.application") }

val releaseVersion = Regex("(?m)^version = \"([^\"]+)\"")
    .find(rootProject.file("../Cargo.toml").readText())!!.groupValues[1]
val aar = providers.gradleProperty("pinariumAar")
val demo = providers.gradleProperty("pinariumDemo")

android {
    namespace = "io.github.devalisina.pinarium.workbench"
    compileSdk = 35
    defaultConfig {
        applicationId = "io.github.devalisina.pinarium.workbench"
        minSdk = 23
        targetSdk = 35
        versionCode = releaseVersion.split(".").let { it[0].toInt() * 1000000 + it[1].toInt() * 1000 + it[2].toInt() }
        versionName = releaseVersion
        ndk { abiFilters += "arm64-v8a" }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    if (demo.isPresent) sourceSets.getByName("main").assets.srcDir(demo.get())
}
dependencies {
    if (aar.isPresent) implementation(files(aar.get()))
    else implementation(project(":pinarium"))
}
