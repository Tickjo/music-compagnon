plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Le SDK officiel Discord (zip du portail développeur) se dézippe dans src/main/cpp/discord_social_sdk/.
// Sans lui, l'application se compile quand même, sans la partie Discord.
val discordSdk = file("src/main/cpp/discord_social_sdk")
val hasDiscordSdk = discordSdk.isDirectory && (discordSdk.listFiles()?.isNotEmpty() == true)

android {
    namespace = "com.musiccompagnon.app"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.musiccompagnon.app"
        minSdk = 26
        targetSdk = 34
        versionCode = 2
        versionName = "0.2.0"
        // Identifiant d'application Discord intégré à l'APK (public, pas secret) : les amis n'ont rien à saisir.
        val discordId = (providers.gradleProperty("discordAppId").orNull ?: "").filter { it.isDigit() }
        buildConfigField("String", "DISCORD_APP_ID", "\"$discordId\"")
        if (hasDiscordSdk) {
            ndk { abiFilters += listOf("arm64-v8a") }
        }
    }
    if (hasDiscordSdk) {
        externalNativeBuild {
            cmake { path = file("src/main/cpp/CMakeLists.txt") }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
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
        compose = true
        buildConfig = true
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation(platform("androidx.compose:compose-bom:2024.09.02"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.runtime:runtime")
    implementation("androidx.compose.foundation:foundation")

    testImplementation("junit:junit:4.13.2")
}
