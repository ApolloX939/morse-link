buildscript {
    dependencies {
        // The Android plugin bundles an older Kotlin than the Compose plugin needs.
        classpath(libs.kotlin.gradle.plugin)
    }
}

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.compose) apply false
}
