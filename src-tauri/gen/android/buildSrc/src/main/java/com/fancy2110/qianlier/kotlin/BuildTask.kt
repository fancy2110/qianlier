package com.fancy2110.qianlier.kotlin
import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations
import org.gradle.api.logging.LogLevel
import java.io.File
import javax.inject.Inject

abstract class BuildTask @Inject constructor(
  private val execOperations: ExecOperations
) : DefaultTask() {

  @Input
  var rootDirRel: String? = null

  @Input
  var target: String? = null

  @Input
  var release: Boolean? = null

  @TaskAction
  fun assemble() {
    val executable = findCargoExecutable()
    try {
      runTauriCli(executable)
    } catch (e: Exception) {
      if (System.getProperty("os.name").lowercase().contains("windows")) {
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
        throw e
      }
    }
  }

  private fun findCargoExecutable(): String {
    // 首先尝试在PATH中查找cargo
    val cargoNames = listOf("cargo", "cargo.exe", "cargo.cmd", "cargo.bat")
    for (cargoName in cargoNames) {
      try {
        execOperations.exec {
          commandLine(cargoName, "--version")
          isIgnoreExitValue = true
        }.assertNormalExitValue()
        return cargoName
      } catch (_: Exception) {
        // 继续尝试
      }
    }

    // 如果在PATH中找不到，尝试通过环境变量CARGO_HOME查找
    val cargoHome = System.getenv("CARGO_HOME")
    if (cargoHome != null) {
      val cargoPath = File(cargoHome, "bin/cargo")
      if (cargoPath.exists() && cargoPath.canExecute()) {
        return cargoPath.absolutePath
      }
    }

    // 尝试通过Rustup获取cargo路径
    try {
      execOperations.exec {
        commandLine("rustup", "which", "cargo")
        isIgnoreExitValue = true
      }.assertNormalExitValue()
      return "cargo"
    } catch (_: Exception) {
      // 忽略
    }

    // 如果所有尝试都失败，返回默认的cargo并让后续执行失败
    logger.warn("Cargo not found in PATH, CARGO_HOME, or via rustup. Defaulting to 'cargo'.")
    return "cargo"
  }

  private fun runTauriCli(executable: String) {
    val rootDirRel = rootDirRel ?: throw GradleException("rootDirRel cannot be null")
    val target = target ?: throw GradleException("target cannot be null")
    val release = release ?: throw GradleException("release cannot be null")

    // 使用新的ExecOperations API
    execOperations.exec {
      workingDir(File(project.projectDir, rootDirRel))
      commandLine(executable, "tauri", "android", "android-studio-script")

      // 根据日志级别添加verbose参数
      if (project.logger.isEnabled(LogLevel.DEBUG)) {
        args("-vv")
      } else if (project.logger.isEnabled(LogLevel.INFO)) {
        args("-v")
      }

      if (release) {
        args("--release")
      }

      args("--target", target)

      // 设置环境变量以确保能找到Rust工具链
      environment("CARGO_TERM_COLOR", "always")

      // 设置standard IO以确保正确的日志输出
      setStandardInput(System.`in`)
      setStandardOutput(System.out)
      setErrorOutput(System.err)
    }.assertNormalExitValue()
  }
}