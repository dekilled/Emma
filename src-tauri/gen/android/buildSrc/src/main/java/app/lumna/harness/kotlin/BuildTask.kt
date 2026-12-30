import java.io.ByteArrayOutputStream
import java.io.File
import org.apache.tools.ant.taskdefs.condition.Os
import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.logging.LogLevel
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.TaskAction
import javax.inject.Inject
import org.gradle.process.ExecOperations

abstract class BuildTask : DefaultTask() {
    @get:Inject
    abstract val execOperations: ExecOperations

    @Input
    var rootDirRel: String? = null
    @Input
    var projectDir: String? = null
    @Input
    var target: String? = null
    @Input
    var release: Boolean? = null

    @TaskAction
    fun assemble() {
        val executable = """npm""";
        try {
            runTauriCli(executable)
        } catch (e: Exception) {
            if (Os.isFamily(Os.FAMILY_WINDOWS)) {
                // Try different Windows-specific extensions
                val fallbacks = listOf(
                    "$executable.exe",
                    "$executable.cmd",
                    "$executable.bat",
                )

                var lastException: Exception = e
                for (fallback in fallbacks) {
                    try {
                        runTauriCli(fallback)
                        return
                    } catch (fallbackException: Exception) {
                        lastException = fallbackException
                    }
                }
                throw lastException
            } else {
                throw e;
            }
        }
    }

    fun runTauriCli(executable: String) {
        val rootDirRel = rootDirRel ?: throw GradleException("rootDirRel cannot be null")
        val target = target ?: throw GradleException("target cannot be null")
        val release = release ?: throw GradleException("release cannot be null")
        val args = listOf("run", "--", "tauri", "android", "android-studio-script");

        val captured = ByteArrayOutputStream()
        val result = execOperations.exec {
            isIgnoreExitValue = true
            standardOutput = captured
            errorOutput = captured
            // O OpenSSL embutido do git procura <triple>-ranlib, que o NDK novo não traz.
            // Apontar AR/RANLIB para o llvm do NDK aqui vale para CI e Android Studio.
            val ndk = listOf("NDK_HOME", "ANDROID_NDK_HOME", "ANDROID_NDK_ROOT")
                .firstNotNullOfOrNull { System.getenv(it)?.takeIf { v -> v.isNotBlank() } }
                ?: listOf("ANDROID_HOME", "ANDROID_SDK_ROOT")
                    .firstNotNullOfOrNull { System.getenv(it)?.takeIf { v -> v.isNotBlank() } }
                    ?.let { File(it, "ndk").listFiles()?.filter { f -> f.isDirectory }?.maxByOrNull { f -> f.name }?.path }
            if (ndk != null) {
                val host = when {
                    Os.isFamily(Os.FAMILY_WINDOWS) -> "windows-x86_64"
                    Os.isFamily(Os.FAMILY_MAC) -> "darwin-x86_64"
                    else -> "linux-x86_64"
                }
                val bin = File(ndk, "toolchains/llvm/prebuilt/$host/bin")
                val ext = if (Os.isFamily(Os.FAMILY_WINDOWS)) ".exe" else ""
                for (triple in listOf("aarch64-linux-android", "armv7-linux-androideabi", "i686-linux-android", "x86_64-linux-android")) {
                    // cc e openssl-src leem nomes diferentes: com hífen, com sublinhado e TARGET_*.
                    for (name in listOf(triple, triple.replace('-', '_'))) {
                        environment("AR_$name", File(bin, "llvm-ar$ext").path)
                        environment("RANLIB_$name", File(bin, "llvm-ranlib$ext").path)
                    }
                }
                environment("ANDROID_NDK_HOME", ndk)
                environment("ANDROID_NDK_ROOT", ndk)
                environment("TARGET_AR", File(bin, "llvm-ar$ext").path)
                environment("TARGET_RANLIB", File(bin, "llvm-ranlib$ext").path)
                environment("AR", File(bin, "llvm-ar$ext").path)
                environment("RANLIB", File(bin, "llvm-ranlib$ext").path)
            }
            workingDir(File(projectDir, rootDirRel))
            executable(executable)
            args(args)
            if (logger.isEnabled(LogLevel.DEBUG)) {
                args("-vv")
            } else if (logger.isEnabled(LogLevel.INFO)) {
                args("-v")
            }
            if (release) {
                args("--release")
            }
            args(listOf("--target", target))
        }
        val log = File(File(projectDir, rootDirRel), "../telas/android-build.log")
        log.parentFile.mkdirs()
        log.writeBytes(captured.toByteArray())
        System.out.write(captured.toByteArray())
        if (result.exitValue != 0) {
            val tail = captured.toString(Charsets.UTF_8).lines().takeLast(25).joinToString("%0A") {
                it.replace("%", "%25").replace("\r", "")
            }
            println("::error title=android-build::$tail")
        }
        result.assertNormalExitValue()
    }
}