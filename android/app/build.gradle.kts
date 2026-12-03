import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
}

// Release-Signatur: Schlüssel liegt NICHT im Repo, sondern unter ~/.code-autofill/signing/keystore.properties
// (oder Pfad per -PsigningProps=...). Fehlt die Datei (CI, F-Droid), wird unsigniert bzw. mit Debug-Schlüssel gebaut.
val signingProps: Properties? = (findProperty("signingProps") as String?
    ?: "${System.getProperty("user.home")}/.code-autofill/signing/keystore.properties")
    .let { file(it) }
    .takeIf { it.exists() }
    ?.let { f -> Properties().apply { f.inputStream().use { load(it) } } }

android {
    namespace = "click.henrik.codeautofill"
    compileSdk = 36

    defaultConfig {
        applicationId = "click.henrik.codeautofill"
        minSdk = 30 // Android 11: Inline-Vorschläge in der Tastaturleiste
        // Bewusst nicht 37: Ab targetSdk 37 hält Android 17 normale Code-SMS drei Stunden zurück.
        targetSdk = 36
        versionCode = 3
        versionName = "1.2.0"
        // AppAuth fängt die Rückkehr aus dem Browser über dieses Schema ab (Google und Microsoft)
        manifestPlaceholders["appAuthRedirectScheme"] = "click.henrik.codeautofill"
    }

    signingConfigs {
        if (signingProps != null) {
            create("release") {
                storeFile = file(signingProps.getProperty("storeFile"))
                storePassword = signingProps.getProperty("storePassword")
                keyAlias = signingProps.getProperty("keyAlias")
                keyPassword = signingProps.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            if (signingProps != null) signingConfig = signingConfigs.getByName("release")
        }
    }

    // F-Droid/IzzyOnDroid: keine Google-Abhängigkeitsinfos im APK (nicht lesbar ohne Google-Schlüssel)
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    // Existing lint findings are recorded in lint-baseline.xml; new ones fail the build.
    lint {
        baseline = file("lint-baseline.xml")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(libs.androidx.autofill)
    // Anmeldung bei Google/Microsoft über den Browser (OAuth 2.0 + PKCE), ohne Google-Play-Dienste
    implementation(libs.appauth)
    implementation(libs.androidx.browser)
    testImplementation(libs.junit)
}
