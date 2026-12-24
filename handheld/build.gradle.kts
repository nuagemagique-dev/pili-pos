// The waiter app of the Sunmi V3H: a build of its own, so that the till app, its verification metadata and
// its lanes stay untouched (WAITER_HANDHELD_PLAN.md, D19). Same plugins, versions and gates as android/.
buildscript {
    // A newer R8 than the one bundled with AGP 8.9.1, so release minification can read Kotlin 2.2 metadata.
    repositories { google() }
    dependencies { classpath(libs.r8) }
}

// Plugins are applied by the modules.
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.android) apply false
    alias(libs.plugins.ktlint) apply false
    alias(libs.plugins.detekt) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.ksp) apply false
    alias(libs.plugins.hilt) apply false
    alias(libs.plugins.roborazzi) apply false
}

// Archives carry no timestamps and a stable entry order.
allprojects {
    tasks.withType<AbstractArchiveTask>().configureEach {
        isPreserveFileTimestamps = false
        isReproducibleFileOrder = true
    }
}

// Lint gates, the same for every module. The rules are those of the till app.
subprojects {
    pluginManager.withPlugin("io.gitlab.arturbosch.detekt") {
        extensions.configure<io.gitlab.arturbosch.detekt.extensions.DetektExtension> {
            buildUponDefaultConfig = true
            allRules = false
            config.setFrom(rootDir.resolve("../android/config/detekt/detekt.yml"))
            source.setFrom(files("src/main/kotlin", "src/test/kotlin", "src/debug/kotlin", "src/release/kotlin"))
        }
        tasks.withType<io.gitlab.arturbosch.detekt.Detekt>().configureEach { exclude("**/build/**") }
    }
    pluginManager.withPlugin("org.jlleitschuh.gradle.ktlint") {
        extensions.configure<org.jlleitschuh.gradle.ktlint.KtlintExtension> {
            android.set(true)
            filter { exclude { it.file.absolutePath.contains("/build/") } }
        }
    }
}
