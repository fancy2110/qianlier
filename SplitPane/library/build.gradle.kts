plugins {
    alias(libs.plugins.kotlinMultiplatform)
    alias(libs.plugins.composeMultiplatform)
    alias(libs.plugins.composeCompiler)
}

kotlin {
    listOf(
        macosX64(),
        macosArm64()
    )
    jvm()

    macosX64 {
        binaries.framework {
            baseName = "splitPaneKit"
        }
    }
    macosArm64 {
        binaries.framework {
            baseName = "splitPaneKit"
        }
    }

    sourceSets {
        all {
            languageSettings {
                optIn("kotlin.RequiresOptIn")
            }
        }

        commonMain.dependencies {
            api(compose.runtime)
            api(compose.foundation)
        }

        val macosMain by creating {
            dependsOn(commonMain.get())
        }

        val macosX64Main by getting {
            dependsOn(macosMain)
        }
        val macosArm64Main by getting {
            dependsOn(macosMain)
        }
    }
}