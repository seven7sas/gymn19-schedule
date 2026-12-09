import java.io.File
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

if (file("google-services.json").exists()) {
    apply(plugin = "com.google.gms.google-services")
}

val localProps = Properties().apply {
    val file = rootProject.file("local.properties")
    if (file.exists()) {
        file.inputStream().use { load(it) }
    }
}

fun resolveSigningProp(envKey: String, propKey: String): String? {
    return System.getenv(envKey)?.trim()?.takeIf { it.isNotEmpty() }
        ?: localProps.getProperty(propKey)?.trim()?.takeIf { it.isNotEmpty() }
}

fun resolveKeystoreFile(rawPath: String?): File? {
    val trimmed = rawPath?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    val direct = File(trimmed)
    if (direct.isAbsolute) return direct
    val fromRoot = rootProject.file(trimmed)
    if (fromRoot.exists()) return fromRoot
    return project.file(trimmed)
}

val releaseStoreFilePath = resolveSigningProp("KEYSTORE_FILE", "release.storeFile")
val releaseStorePassword = resolveSigningProp("KEYSTORE_PASSWORD", "release.storePassword")
val releaseKeyAlias = resolveSigningProp("KEY_ALIAS", "release.keyAlias")
val releaseKeyPassword = resolveSigningProp("KEY_PASSWORD", "release.keyPassword")
val releaseKeystoreFile = resolveKeystoreFile(releaseStoreFilePath)
val hasReleaseSigning = releaseKeystoreFile != null &&
    releaseKeystoreFile.exists() &&
    !releaseStorePassword.isNullOrBlank() &&
    !releaseKeyAlias.isNullOrBlank() &&
    !releaseKeyPassword.isNullOrBlank()

if (hasReleaseSigning) {
    println("Signing release APK with: RELEASE keystore")
} else {
    if (System.getenv("CI") == "true") {
        throw GradleException(
            "Release signing keystore is missing or incomplete in CI. " +
                "Ensure KEYSTORE_FILE, KEYSTORE_PASSWORD, KEY_ALIAS, and KEY_PASSWORD are set."
        )
    }
    println("WARNING: Signing release APK with DEBUG keystore")
}

android {
    namespace = "ru.gymn19.schedulewidget"
    compileSdk = 35

    defaultConfig {
        applicationId = "ru.gymn19.schedulewidget"
        minSdk = 26
        targetSdk = 35
        versionCode = 15
        versionName = "1.3.4"
        buildConfigField("String", "GITHUB_REPO", "\"seven7sas/gymn19-schedule\"")
    }

    signingConfigs {
        create("release") {
            if (hasReleaseSigning) {
                storeFile = releaseKeystoreFile
                storePassword = releaseStorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = if (hasReleaseSigning) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    applicationVariants.all {
        val variant = this
        variant.outputs.all {
            val output = this as com.android.build.gradle.internal.api.BaseVariantOutputImpl
            if (variant.buildType.name == "release") {
                output.outputFileName = "Gymn19Schedule-v${variant.versionName}.apk"
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        viewBinding = true
        buildConfig = true
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.recyclerview:recyclerview:1.3.2")
    implementation("androidx.work:work-runtime-ktx:2.10.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation(platform("com.google.firebase:firebase-bom:33.7.0"))
    implementation("com.google.firebase:firebase-messaging")
    testImplementation("junit:junit:4.13.2")
}
