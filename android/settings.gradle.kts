pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // AAR local du SDK Discord (voir README) : n'existe que si le fichier a été ajouté.
        if (file("app/libs/discord_partner_sdk.aar").isFile) flatDir { dirs("app/libs") }
    }
}
rootProject.name = "MusicCompagnonAndroid"
include(":app")
