plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Tin Pan's version lives in one place, the workspace's Cargo.toml.
val tinPanVersion = Regex("""(?m)^version = "([^"]+)"""").find(rootProject.file("../Cargo.toml").readText())!!.groupValues[1]

// The Kotlin half of rustls-platform-verifier must be the version Cargo.lock has for its Rust half.
val verifierVersion = rootProject.file("../Cargo.lock").readText()
    .substringAfter("name = \"rustls-platform-verifier-android\"").substringAfter("version = \"").substringBefore("\"")

// Android installs a release over another only when its number is higher: 2.11.0 is 2011000.
val tinPanVersionCode = tinPanVersion.substringBefore('-').split('.').map { it.toInt() }.let { (major, minor, patch) -> major * 1_000_000 + minor * 1_000 + patch }

// The release key, never in the repository: a keystore file and its passwords, from the environment
// (make-release-key.ps1 makes one; on GitHub they come from the ANDROID_* secrets).
val releaseKeystore: String? = System.getenv("TINPAN_ANDROID_KEYSTORE")?.takeIf { it.isNotBlank() }

android {
    namespace = "land.melendez.tinpan"
    compileSdk = 36

    defaultConfig {
        applicationId = "land.melendez.tinpan"
        minSdk = 26
        targetSdk = 35
        versionCode = tinPanVersionCode
        versionName = tinPanVersion
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = System.getenv("TINPAN_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("TINPAN_ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("TINPAN_ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            // Without the release key a release build is left unsigned, and can't be installed.
            signingConfig = signingConfigs.findByName("release")
            // Kept as written: Tin Pan's Rust code reaches some of these classes by name.
            isMinifyEnabled = false
        }
    }

    // One APK for phones (arm64-v8a), one for the emulator (x86_64), and one with both: a phone's is about
    // half the size, small enough to send.
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = true
        }
    }

    // Tin Pan's own library is most of the app: kept compressed in the APK and unpacked when it's installed.
    packaging {
        jniLibs { useLegacyPackaging = true }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    // Plays the songs: Suno's are Opus in M4A, which ExoPlayer reads on every Android version.
    implementation("androidx.media3:media3-exoplayer:1.6.1")
    // The notification, lock screen and headset controls, and playing in the background.
    implementation("androidx.media3:media3-session:1.6.1")
    implementation("org.rustls:rustls-platform-verifier:$verifierVersion")
}
