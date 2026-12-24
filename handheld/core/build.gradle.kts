// :core is the Android library around the client core (crates/pos-handheld), built like android/pos-core:
//   - The arm64-v8a library comes from cargo-ndk, the android-flavour UniFFI bindings are generated in library
//     mode from its UNSTRIPPED output. Generated code is never committed.
//   - The debug variant links the simulated payment provider (cargo feature `simulator`); the release variant
//     is built without it, from a cargo output of its own.
//   - Host unit tests load the same bindings against the host library, so a drift of the interface fails here.
import com.android.build.api.variant.HostTestBuilder
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.ktlint)
    alias(libs.plugins.detekt)
}

val repoRoot: File = rootDir.parentFile
val pinnedNdk = "27.1.12297006"
val libName = "libpos_handheld"
val isMac = System.getProperty("os.name").lowercase().contains("mac")
val hostTarget = File(repoRoot, "target/handheld-host")
val hostLibDir = File(hostTarget, "debug")

// DECISIONS 11.4: rustup's cargo must come first on PATH.
fun Exec.cargoEnv(workDir: File) {
    workingDir = workDir
    environment("PATH", "${System.getProperty("user.home")}/.cargo/bin:${System.getenv("PATH")}")
    environment.remove("CARGO_TARGET_DIR")
}

// Everything cargo can read for this library.
val rustInputs =
    fileTree(repoRoot) {
        include("crates/**/*.rs", "crates/**/Cargo.toml", "crates/pos-handheld/uniffi.toml")
        include("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "android/rust/Cargo.lock")
        exclude("**/target/**", "**/build/**", "**/.gradle/**")
    }

// A directory copy whose output AGP wires as a generated source of one variant.
abstract class VariantCopy
    @Inject
    constructor(
        private val fs: FileSystemOperations,
    ) : DefaultTask() {
        @get:InputDirectory
        @get:PathSensitive(PathSensitivity.RELATIVE)
        abstract val source: DirectoryProperty

        @get:OutputDirectory
        abstract val target: DirectoryProperty

        @TaskAction
        fun copy() {
            fs.sync {
                from(source)
                into(target)
            }
        }
    }

android {
    namespace = "dev.nuagemagique.pilipos.waiter.core"
    compileSdk = 36
    ndkVersion = pinnedNdk

    defaultConfig {
        minSdk = 33
        ndk { abiFilters += "arm64-v8a" }
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        // 16 KB pages: libraries stay page-aligned inside the APK instead of being extracted.
        jniLibs { useLegacyPackaging = false }
    }

    lint {
        abortOnError = true
        warningsAsErrors = false
        checkReleaseBuilds = true
        lintConfig = file("lint.xml")
        disable += setOf("GradleDependency", "AndroidGradlePluginVersion", "NewerVersionAvailable")
    }
}

kotlin {
    jvmToolchain(17)
    compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) }
}

androidComponents {
    beforeVariants(selector().withBuildType("release")) { it.hostTests[HostTestBuilder.UNIT_TEST_TYPE]?.enable = false }

    onVariants { variant ->
        val cap = variant.name.replaceFirstChar { it.uppercase() }
        val features = if (variant.buildType == "debug") listOf("--features", "simulator") else emptyList()
        val cargoTarget = File(repoRoot, "target/handheld-${variant.name}")
        val unstripped = File(cargoTarget, "aarch64-linux-android/android-release/$libName.so")
        val jniLibs = layout.buildDirectory.dir("generated/cargo-ndk/${variant.name}")
        val bindings = layout.buildDirectory.dir("generated/uniffi/${variant.name}")

        val cargoNdk =
            tasks.register<Exec>("cargoNdkBuild$cap") {
                description = "Builds $libName.so for arm64-v8a (API 33) with cargo-ndk."
                cargoEnv(repoRoot)
                inputs.files(rustInputs)
                inputs.property("features", features)
                outputs.dir(jniLibs)
                outputs.file(unstripped)
                val ndkDir = androidComponents.sdkComponents.ndkDirectory
                doFirst {
                    environment("ANDROID_NDK_HOME", ndkDir.get().asFile.absolutePath)
                    jniLibs.get().asFile.deleteRecursively()
                }
                commandLine(
                    listOf("cargo", "ndk", "-t", "arm64-v8a", "--platform", "33", "-o", jniLibs.get().asFile.absolutePath) +
                        listOf("build", "--locked", "--lib", "--profile", "android-release", "-p", "pos-handheld") +
                        features + listOf("--target-dir", cargoTarget.absolutePath),
                )
            }
        val bindgen =
            tasks.register<Exec>("uniffiBindgen$cap") {
                description = "Generates the android-flavour Kotlin bindings from the unstripped library."
                cargoEnv(File(repoRoot, "android/rust"))
                dependsOn(cargoNdk)
                val config = File(repoRoot, "crates/pos-handheld/uniffi.toml")
                inputs.files(unstripped, config, File(repoRoot, "android/rust/Cargo.lock"))
                outputs.dir(bindings)
                doFirst { bindings.get().asFile.deleteRecursively() }
                commandLine(
                    "cargo",
                    "run",
                    "--locked",
                    "-p",
                    "uniffi-bindgen",
                    "--",
                    "generate",
                    "--library",
                    unstripped.absolutePath,
                    "--language",
                    "kotlin",
                    "--config",
                    config.absolutePath,
                    "--out-dir",
                    bindings.get().asFile.absolutePath,
                    "--no-format",
                )
            }
        val jniLibsCopy =
            tasks.register<VariantCopy>("copyJniLibs$cap") {
                dependsOn(cargoNdk)
                source.set(jniLibs)
            }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(jniLibsCopy, VariantCopy::target)
        val bindingsCopy =
            tasks.register<VariantCopy>("copyUniffiBindings$cap") {
                dependsOn(bindgen)
                source.set(bindings)
            }
        variant.sources.java?.addGeneratedSourceDirectory(bindingsCopy, VariantCopy::target)
    }
}

dependencies {
    // AAR on the device: it carries libjnidispatch.so per ABI. The unit tests add the plain jar below.
    implementation("net.java.dev.jna:jna:${libs.versions.jna.get()}@aar")
    implementation(libs.kotlinx.coroutines.core)
    // The generated bindings use @RequiresApi (android_cleaner).
    implementation(libs.androidx.annotation)

    // Plain jar: it carries libjnidispatch for macOS and Linux (host unit tests only).
    testImplementation(libs.jna)
    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}

val cargoBuildHost =
    tasks.register<Exec>("cargoBuildHost") {
        description = "Builds the host library of pos-handheld for the unit tests."
        cargoEnv(repoRoot)
        inputs.files(rustInputs)
        outputs.file(File(hostLibDir, libName + if (isMac) ".dylib" else ".so"))
        commandLine(
            "cargo",
            "build",
            "--locked",
            "--lib",
            "-p",
            "pos-handheld",
            "--features",
            "simulator",
            "--target-dir",
            hostTarget.absolutePath,
        )
    }

tasks.withType<Test>().matching { it.name == "testDebugUnitTest" }.configureEach {
    dependsOn(cargoBuildHost)
    inputs.files(cargoBuildHost)
    systemProperty("jna.library.path", hostLibDir.absolutePath)
    testLogging { exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL }
}
