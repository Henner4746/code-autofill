plugins {
    alias(libs.plugins.android.application)
}

android {
    namespace = "click.henrik.codeautofill"
    compileSdk = 36

    defaultConfig {
        applicationId = "click.henrik.codeautofill"
        minSdk = 30 // Android 11: Inline-Vorschläge in der Tastaturleiste
        // Bewusst nicht 37: Ab targetSdk 37 hält Android 17 normale Code-SMS drei Stunden zurück.
        targetSdk = 36
        versionCode = 1
        versionName = "1.0.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // Zum Selbstinstallieren reicht die Debug-Signatur dieses PCs; Updates müssen mit demselben Schlüssel kommen.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(libs.androidx.autofill)
}
