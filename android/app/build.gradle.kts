import java.util.Properties
import javax.inject.Inject
import org.gradle.process.ExecOperations
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

val rustRoot = rootProject.layout.projectDirectory.dir("..")
val ndk = "28.2.13676358"

val appVersion = providers.gradleProperty("appVersion").getOrElse("0.1.0")

/** Android installs an update only if this number has not gone down. */
val appVersionCode = Regex("""(\d+)\.(\d{1,2})\.(\d{1,2})""").matchEntire(appVersion)
    ?.destructured
    ?.let { (major, minor, patch) -> major.toInt() * 10_000 + minor.toInt() * 100 + patch.toInt() }
    ?: error("The version must look like 1.2.3, with at most two digits after each dot: $appVersion")

// Neither file is in Git. Without them, release builds are left unsigned.
val signingFile = rootProject.file("release.properties")

android {
    namespace = "io.github.apollox939.morselink"
    compileSdk = 37
    ndkVersion = ndk

    defaultConfig {
        applicationId = "io.github.apollox939.morselink"
        minSdk = 26
        targetSdk = 37
        versionCode = appVersionCode
        versionName = appVersion
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }
    if (signingFile.exists()) {
        val secret = Properties().apply { signingFile.inputStream().use(::load) }
            .getProperty("password")
        val releaseKey = signingConfigs.create("release") {
            storeFile = rootProject.file("release.jks")
            storePassword = secret
            keyAlias = "release"
            keyPassword = secret
        }
        buildTypes.getByName("release") { signingConfig = releaseKey }
    }
    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions { jvmTarget = JvmTarget.JVM_17 }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.activity.compose)
    implementation(libs.compose.material3)
    implementation(libs.coroutines.android)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.okhttp)
    implementation(variantOf(libs.jna) { artifactType("aar") })

    testImplementation(libs.coroutines.test)
    testImplementation(libs.jna)
    testImplementation(libs.junit)
}

/** Runs Cargo, which decides for itself what is out of date. */
abstract class CargoTask : DefaultTask() {
    @get:Inject
    abstract val execOperations: ExecOperations

    @get:Internal
    abstract val workspace: DirectoryProperty

    init {
        outputs.upToDateWhen { false }
    }

    protected fun cargo(vararg arguments: String, environment: Map<String, String> = emptyMap()) {
        execOperations.exec {
            workingDir(workspace)
            environment(environment)
            commandLine("cargo", *arguments)
        }
    }
}

/** Builds the bridge and the server for this computer. */
abstract class BuildHostRust : CargoTask() {
    @TaskAction
    fun run() = cargo("build", "-p", "morse-android", "-p", "morse-server")
}

abstract class GenerateBindings : CargoTask() {
    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    @TaskAction
    fun run() {
        val library = System.mapLibraryName("morse_android")
        cargo(
            "run", "-p", "uniffi-bindgen", "--", "generate", "target/debug/$library",
            "--language", "kotlin", "--no-format",
            "--out-dir", outputDirectory.get().asFile.path,
        )
    }
}

abstract class BuildAndroidRust : CargoTask() {
    @get:Input
    abstract val ndkPath: Property<String>

    @get:Input
    abstract val minSdk: Property<Int>

    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    @TaskAction
    fun run() = cargo(
        "ndk", "-t", "arm64-v8a", "-t", "armeabi-v7a", "-t", "x86_64",
        "-P", minSdk.get().toString(), "-o", outputDirectory.get().asFile.path,
        "build", "--release", "-p", "morse-android",
        environment = mapOf("ANDROID_NDK_HOME" to ndkPath.get()),
    )
}

val buildHostRust = tasks.register<BuildHostRust>("buildHostRust") { workspace = rustRoot }
val generateBindings = tasks.register<GenerateBindings>("generateBindings") {
    dependsOn(buildHostRust)
    workspace = rustRoot
}
val buildAndroidRust = tasks.register<BuildAndroidRust>("buildAndroidRust") {
    workspace = rustRoot
    minSdk = 26
    ndkPath = androidComponents.sdkComponents.sdkDirectory.map { "$it/ndk/$ndk" }
}

androidComponents.onVariants { variant ->
    variant.sources.kotlin?.addGeneratedSourceDirectory(
        generateBindings, GenerateBindings::outputDirectory,
    )
    variant.sources.jniLibs?.addGeneratedSourceDirectory(
        buildAndroidRust, BuildAndroidRust::outputDirectory,
    )
}

tasks.withType<Test>().configureEach {
    dependsOn(buildHostRust)
    val debug = rustRoot.dir("target/debug").asFile
    systemProperty("jna.library.path", debug.path)
    systemProperty("morse.server", debug.resolve("morse-server").path)
    jvmArgs("--enable-native-access=ALL-UNNAMED")
}
