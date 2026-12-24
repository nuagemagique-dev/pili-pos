pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
    versionCatalogs {
        // One set of versions for both apps: the catalog of the till, never edited for this one.
        create("libs") { from(files("../android/gradle/libs.versions.toml")) }
        create("handheld") { from(files("gradle/handheld.versions.toml")) }
    }
}

rootProject.name = "pili-service"
include(":core")
include(":app")
