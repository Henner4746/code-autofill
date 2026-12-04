// AGP 9 has Kotlin built in; no separate Kotlin plugin is needed.
plugins {
    alias(libs.plugins.android.application) apply false
}

// Build output goes to %LOCALAPPDATA% (synced folders such as Google Drive otherwise hold files open).
// In CI (no LOCALAPPDATA) everything stays in the usual build folder.
val buildRoot = (findProperty("buildRoot") as String?)
    ?: System.getenv("LOCALAPPDATA")?.let { "$it/Builds/code-autofill" }
if (buildRoot != null) {
    allprojects {
        layout.buildDirectory.set(file("$buildRoot/${project.name}"))
    }
}
