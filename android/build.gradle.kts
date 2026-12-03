// AGP 9 bringt Kotlin eingebaut mit; ein eigenes Kotlin-Plugin ist nicht nötig.
plugins {
    alias(libs.plugins.android.application) apply false
}

// Build-Ausgaben unter %LOCALAPPDATA% (synchronisierte Ordner wie Google Drive halten sonst Dateien fest).
// In CI (kein LOCALAPPDATA) bleibt alles im normalen build-Ordner.
val buildRoot = (findProperty("buildRoot") as String?)
    ?: System.getenv("LOCALAPPDATA")?.let { "$it/Builds/code-autofill" }
if (buildRoot != null) {
    allprojects {
        layout.buildDirectory.set(file("$buildRoot/${project.name}"))
    }
}
