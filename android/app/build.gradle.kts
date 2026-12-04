import java.util.Properties

/**
 * Copies the companion's service list (companion/src/services.json) into generated assets at build time.
 * The app has no committed copy, so the phone and the companion can never disagree about services or
 * which of them are banks and payment services.
 */
abstract class SyncSharedServices : DefaultTask() {
    @get:InputFile
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val servicesJson: RegularFileProperty

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        servicesJson.get().asFile.copyTo(File(out, "services.json"), overwrite = true)
    }
}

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

    buildFeatures {
        // BuildConfig.VERSION_NAME for the version line (instead of a package manager call at startup)
        buildConfig = true
    }

    androidResources {
        // The app speaks English and German only; the libraries' other translations (AppCompat, Core) are never
        // seen in this app and made up most of resources.arsc
        localeFilters += listOf("en", "de")
    }

    packaging {
        resources {
            // Kotlin metadata for kotlin-reflect (not used) and library version markers: not needed at runtime
            excludes += listOf("**/*.kotlin_builtins", "META-INF/*.version")
        }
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

// Shared with the companion: the service list and the test fixtures live in companion/ only.
val companionDir = layout.projectDirectory.dir("../../companion")

val syncSharedServices = tasks.register<SyncSharedServices>("syncSharedServices") {
    servicesJson.set(companionDir.file("src/services.json"))
}

androidComponents {
    onVariants { variant ->
        variant.sources.assets?.addGeneratedSourceDirectory(syncSharedServices, SyncSharedServices::outputDir)
    }
}

// Unit tests read the shared fixtures and services.json straight from companion/ (see Shared.kt in src/test).
tasks.withType<Test>().configureEach {
    val companion = companionDir.asFile
    inputs.dir(companionDir.dir("test/fixtures")).withPathSensitivity(PathSensitivity.RELATIVE).withPropertyName("sharedFixtures")
    inputs.file(companionDir.file("src/services.json")).withPathSensitivity(PathSensitivity.NONE).withPropertyName("sharedServices")
    systemProperty("codehop.companionDir", companion.absolutePath)
}

dependencies {
    implementation(libs.androidx.autofill)
    // Anmeldung bei Google/Microsoft über den Browser (OAuth 2.0 + PKCE), ohne Google-Play-Dienste
    implementation(libs.appauth)
    implementation(libs.androidx.browser)
    testImplementation(libs.junit)
    testImplementation(libs.orgjson)
}
