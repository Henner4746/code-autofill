import org.gradle.process.ExecOperations
import java.io.ByteArrayOutputStream
import java.util.Properties
import javax.inject.Inject

/**
 * Builds the native library (rust/crates/codehop-android) for every ABI with cargo-ndk into one jniLibs folder.
 * Release Rust for debug and release APKs alike (a debug Rust build is large and slow). Incremental: it runs again
 * only when a Rust source, the lock file, the service list, the ABIs or the NDK change; cargo itself then rebuilds
 * only what changed. Needs Rust, its Android targets and cargo-ndk (see rust/crates/codehop-android/README.md).
 */
abstract class CargoNdkBuild : DefaultTask() {
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection

    @get:Input
    abstract val abis: ListProperty<String>

    @get:Input
    abstract val minSdk: Property<Int>

    @get:Input
    abstract val ndkVersion: Property<String>

    /** The NDK of [ndkVersion]; its location does not change the output. */
    @get:Internal
    abstract val ndkDir: DirectoryProperty

    /** rust/, where cargo runs. */
    @get:Internal
    abstract val workspace: DirectoryProperty

    /** Prefixes cut from the source paths that Rust embeds (panic locations), so no local path ends up in the APK. */
    @get:Input
    abstract val remap: ListProperty<String>

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @get:Inject
    abstract val exec: ExecOperations

    @TaskAction
    fun build() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        // The standard library's sources as rustc names them when rust-src is not installed, whatever the toolchain
        // is called locally: /rustc/<commit>
        val sysroot = run("rustc", "--print", "sysroot").trim()
        val commit = run("rustc", "-vV").lines().firstOrNull { it.startsWith("commit-hash:") }?.substringAfter(':')?.trim()
        val std = if (commit != null) listOf("${File(sysroot, "lib/rustlib/src/rust").absolutePath}=/rustc/$commit") else emptyList()
        val flags = (remap.get() + std).flatMap { listOf("--remap-path-prefix", it) }
        exec.exec {
            workingDir = workspace.get().asFile
            executable = "cargo"
            args = listOf("ndk") + abis.get().flatMap { listOf("-t", it) } +
                listOf("--platform", minSdk.get().toString(), "-o", out.absolutePath) +
                listOf("build", "--release", "--locked", "-p", "codehop-android")
            environment("ANDROID_NDK_HOME", ndkDir.get().asFile.absolutePath)
            // Unit separator between flags, as cargo expects in CARGO_ENCODED_RUSTFLAGS
            environment("CARGO_ENCODED_RUSTFLAGS", flags.joinToString("\u001f"))
        }
    }

    private fun run(vararg command: String): String {
        val out = ByteArrayOutputStream()
        exec.exec {
            workingDir = workspace.get().asFile
            commandLine(*command)
            standardOutput = out
        }
        return out.toString(Charsets.UTF_8)
    }
}

/**
 * Regenerates the committed Kotlin bindings (src/main/java/click/henrik/codeautofill/core/codehop_android.kt) from
 * the Rust library with UniFFI: run `./gradlew generateRustBindings` after changing the exported Rust API. Not part
 * of the build; CI checks that the committed file is current.
 */
abstract class GenerateRustBindings : DefaultTask() {
    @get:Internal
    abstract val workspace: DirectoryProperty

    @get:Internal
    abstract val outputDir: DirectoryProperty

    @get:Inject
    abstract val exec: ExecOperations

    @TaskAction
    fun generate() {
        val rust = workspace.get().asFile
        val target = System.getenv("CARGO_TARGET_DIR")?.let(::File) ?: File(rust, "target")
        val os = System.getProperty("os.name").lowercase()
        val lib = when {
            os.contains("windows") -> "codehop_android.dll"
            os.contains("mac") -> "libcodehop_android.dylib"
            else -> "libcodehop_android.so"
        }
        exec.exec {
            workingDir = rust
            commandLine("cargo", "build", "--locked", "-p", "codehop-android")
        }
        val tmp = File(temporaryDir, "out").apply { deleteRecursively() }
        exec.exec {
            workingDir = rust
            commandLine(
                "cargo", "run", "--locked", "-q", "-p", "codehop-android", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
                "generate", "--library", File(target, "debug/$lib").absolutePath, "--language", "kotlin",
                "--out-dir", tmp.absolutePath, "--no-format",
            )
        }
        val generated = File(tmp, "click/henrik/codeautofill/core/codehop_android.kt")
        val dest = File(outputDir.get().asFile, "click/henrik/codeautofill/core/codehop_android.kt")
        dest.parentFile.mkdirs()
        generated.copyTo(dest, overwrite = true)
    }
}

plugins {
    alias(libs.plugins.android.application)
}

// Release signing: the key is NOT in the repo but in ~/.code-autofill/signing/keystore.properties
// (or a path given with -PsigningProps=...). Without that file (CI, F-Droid) the build is unsigned or debug-signed.
val signingProps: Properties? = (findProperty("signingProps") as String?
    ?: "${System.getProperty("user.home")}/.code-autofill/signing/keystore.properties")
    .let { file(it) }
    .takeIf { it.exists() }
    ?.let { f -> Properties().apply { f.inputStream().use { load(it) } } }

// The updater of the APK distributed on GitHub (Updates.kt, src/updater/AndroidManifest.xml). On by default; the
// F-Droid recipe builds with -Pcodehop.updater=false, which leaves out the install permission and the update
// components. At run time it also needs the release signature (UpdateGate), so debug builds never update themselves.
val updaterBuild = (findProperty("codehop.updater") as String?)?.toBooleanStrictOrNull() ?: true

// End-to-end test of the updater only (rust/crates/codehop-android/README.md): -Pcodehop.updateTestApi=<url> adds the
// build type "updateTest", a release build that asks this fake GitHub API instead of api.github.com. Without the
// property the build type does not exist, and every other build talks to api.github.com only.
val updateTestApi = findProperty("codehop.updateTestApi") as String?

android {
    namespace = "click.henrik.codeautofill"
    compileSdk = 36
    // Builds the native library (cargo-ndk); pinned so release builds are reproducible (rust/crates/codehop-android/README.md)
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "click.henrik.codeautofill"
        minSdk = 30 // Android 11: Inline-Vorschläge in der Tastaturleiste
        // Deliberately not 37: from targetSdk 37 on, Android 17 holds back ordinary code SMS for three hours.
        targetSdk = 36
        versionCode = 4
        versionName = "2.0.0"
        // The ABIs the native library is built for (cargoNdkBuild reads them from here): 64-bit ARM phones, older
        // 32-bit ARM phones (Android Go), x86_64 (emulator, ChromeOS). Also drops JNA's libjnidispatch.so for others.
        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        }
        // AppAuth catches the return from the browser through this scheme (Google and Microsoft)
        manifestPlaceholders["appAuthRedirectScheme"] = "click.henrik.codeautofill"
        buildConfigField("boolean", "UPDATER", updaterBuild.toString())
        buildConfigField("String", "UPDATE_API", "\"https://api.github.com\"")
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
        // Native libraries compressed in the APK and extracted at install: the APK carries three ABIs, the phone
        // keeps only its own, so this is smaller to download and to store than uncompressed, page-aligned copies
        jniLibs {
            useLegacyPackaging = true
        }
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
        if (updateTestApi != null) {
            create("updateTest") {
                initWith(getByName("release"))
                matchingFallbacks += "release"
                buildConfigField("String", "UPDATE_API", "\"$updateTestApi\"")
            }
        }
    }

    // F-Droid/IzzyOnDroid: no Google dependency metadata in the APK (unreadable without Google's key)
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

// The native library: codehop-core and the app's Rust code (rust/crates/codehop-android).
val rustDir = layout.projectDirectory.dir("../../rust")
val repoDir = layout.projectDirectory.dir("../..")

val cargoNdkBuild = tasks.register<CargoNdkBuild>("cargoNdkBuild") {
    sources.from(
        rustDir.file("Cargo.toml"),
        rustDir.file("Cargo.lock"),
        fileTree(rustDir.dir("crates/codehop-android")) { include("Cargo.toml", "uniffi.toml", "src/**") },
        fileTree(rustDir.dir("crates/codehop-core")) { include("Cargo.toml", "src/**", "data/**") },
        // Embedded by codehop-core at compile time
        repoDir.file("shared/services.json"),
    )
    abis.set(android.defaultConfig.ndk.abiFilters.sorted())
    minSdk.set(30)
    ndkVersion.set(android.ndkVersion)
    ndkDir.set(androidComponents.sdkComponents.ndkDirectory)
    workspace.set(rustDir)
    val home = System.getProperty("user.home")
    // rustc applies the last matching prefix: the user's home first, the more precise places after it (the standard
    // library's sources are added when the task runs)
    remap.set(
        listOf(
            home to "/home",
            (System.getenv("CARGO_HOME") ?: "$home/.cargo") to "/cargo",
            repoDir.asFile.absolutePath to "/codehop",
        ).map { (from, to) -> "${file(from).absolutePath}=$to" },
    )
    outputDir.set(layout.buildDirectory.dir("rustJniLibs"))
}

tasks.register<GenerateRustBindings>("generateRustBindings") {
    workspace.set(rustDir)
    outputDir.set(layout.projectDirectory.dir("src/main/java"))
}

// -Pcodehop.skipRust=true leaves the native library out (the CodeQL Kotlin build, which only compiles Kotlin).
val skipRust = (findProperty("codehop.skipRust") as String?).toBoolean()

androidComponents {
    onVariants { variant ->
        if (!skipRust) variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoNdkBuild, CargoNdkBuild::outputDir)
        if (updaterBuild) variant.sources.manifests.addStaticManifestFile("src/updater/AndroidManifest.xml")
    }
}

dependencies {
    implementation(libs.androidx.autofill)
    // Google/Microsoft sign-in through the browser (OAuth 2.0 + PKCE), without Google Play services
    implementation(libs.appauth)
    implementation(libs.androidx.browser)
    // The Kotlin bindings of the native library call it through JNA (UniFFI)
    implementation(variantOf(libs.jna) { artifactType("aar") })
    testImplementation(libs.junit)
}
