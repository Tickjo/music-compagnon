plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Le SDK officiel Discord pour Android (discord_partner_sdk.aar, dans le zip du portail développeur : lib/release/) se place
// dans app/libs/. Sans lui, l'application se compile quand même, sans la partie Discord.
val hasDiscordSdk = file("libs/discord_partner_sdk.aar").isFile

android {
    namespace = "com.musiccompagnon.app"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.musiccompagnon.app"
        minSdk = 26
        targetSdk = 34
        versionCode = 10
        versionName = "0.6.1"
        // Identifiants d'applications Discord intégrés à l'APK (publics, pas secrets) : une application par lecteur,
        // pour que le profil affiche « Écoute Deezer » ou « Écoute Spotify ». Les amis n'ont rien à saisir.
        for ((prop, field) in listOf("discordDeezerId" to "DISCORD_DEEZER_ID", "discordSpotifyId" to "DISCORD_SPOTIFY_ID")) {
            val id = (providers.gradleProperty(prop).orNull ?: "").filter { it.isDigit() }
            buildConfigField("String", field, "\"$id\"")
        }
        if (hasDiscordSdk) {
            ndk { abiFilters += listOf("arm64-v8a") }
        }
    }
    if (hasDiscordSdk) {
        externalNativeBuild {
            cmake { path = file("src/main/cpp/CMakeLists.txt") }
        }
    }

    // Clé de signature STABLE (fournie par le workflow) : sans elle, chaque compilation est signée avec une clé de debug
    // différente et Android refuse la mise à jour par-dessus l'ancienne version (« package en conflit »).
    val keystore = (project.findProperty("androidKeystore") as String?)?.takeIf { it.isNotBlank() && file(it).exists() }
    if (keystore != null) {
        signingConfigs {
            create("stable") {
                storeFile = file(keystore)
                storePassword = project.findProperty("androidKeystorePass") as String
                keyAlias = "musiccompagnon"
                keyPassword = project.findProperty("androidKeystorePass") as String
            }
        }
    }

    buildTypes {
        debug {
            if (keystore != null) signingConfig = signingConfigs.getByName("stable")
        }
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
        prefab = hasDiscordSdk
        buildConfig = true
    }
}

dependencies {
    if (hasDiscordSdk) implementation(group = "", name = "discord_partner_sdk", ext = "aar")
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation(platform("androidx.compose:compose-bom:2024.09.02"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.runtime:runtime")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.animation:animation")

    testImplementation("junit:junit:4.13.2")
}
