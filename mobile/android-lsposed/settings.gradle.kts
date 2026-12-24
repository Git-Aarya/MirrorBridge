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
        maven {
            name = "Xposed"
            url = uri("https://api.xposed.info/")
        }
    }
}

rootProject.name = "MirrorBridgeLSPosed"
include(":app")
