plugins {
    id("com.android.library")
    id("maven-publish")
}

val releaseVersion = Regex("(?m)^version = \"([^\"]+)\"")
    .find(rootProject.file("../Cargo.toml").readText())!!.groupValues[1]

group = "io.github.devalisina"
version = releaseVersion

android {
    namespace = "io.github.devalisina.pinarium"
    compileSdk = 35

    defaultConfig {
        minSdk = 23
        ndk { abiFilters += "arm64-v8a" }
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }

    sourceSets.getByName("main").jniLibs.srcDir(layout.buildDirectory.dir("generated/jniLibs"))

    publishing {
        singleVariant("release") { withSourcesJar() }
    }
}

val prepareNative = tasks.register<Exec>("prepareNative") {
    val root = rootProject.projectDir.parentFile
    workingDir(root)
    commandLine("bash", "android/scripts/build-native.sh", layout.buildDirectory.dir("generated/jniLibs").get().asFile.absolutePath)
    inputs.file(root.resolve("Cargo.toml"))
    inputs.files(root.resolve("src"), root.resolve("include"), file("src/main/cpp"), root.resolve("android/scripts/build-native.sh"))
    inputs.file(root.resolve("target/aarch64-linux-android/release/libpinarium.so"))
    inputs.property("ndk", providers.environmentVariable("ANDROID_NDK_HOME").orElse(providers.environmentVariable("ANDROID_NDK_LATEST_HOME")).orElse(""))
    outputs.dir(layout.buildDirectory.dir("generated/jniLibs"))
}

tasks.named("preBuild").configure { dependsOn(prepareNative) }

afterEvaluate {
    publishing {
        publications {
            create<MavenPublication>("release") {
                from(components["release"])
                groupId = "io.github.devalisina"
                artifactId = "pinarium-android"
                version = releaseVersion
                pom {
                    name.set("Pinarium Android")
                    description.set("Embedded-system simulation library for Android")
                    url.set("https://github.com/DevAlisina/Pinarium")
                }
            }
        }
        repositories {
            maven {
                name = "distribution"
                url = uri(rootProject.layout.buildDirectory.dir("repository"))
            }
        }
    }
}
