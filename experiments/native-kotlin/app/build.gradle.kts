import org.gradle.api.tasks.testing.Test
import org.gradle.testing.jacoco.plugins.JacocoPluginExtension
import org.gradle.testing.jacoco.plugins.JacocoTaskExtension
import org.gradle.testing.jacoco.tasks.JacocoReport

plugins { id("com.android.application") }
android {
    namespace = "com.intrepion.pong.nativekotlin"
    compileSdk = 35
    defaultConfig { applicationId = "com.intrepion.pong.nativekotlin"; minSdk = 26; targetSdk = 35; versionCode = 1; versionName = "1.0" }
}
dependencies { testImplementation("junit:junit:4.13.2") }


// This report does not change the APK or the ordinary unit-test task.
val collectAndroidCoverage = providers.gradleProperty("pongAndroidCoverage").orNull == "true"
if (collectAndroidCoverage) {
    android.sourceSets.named("test") {
        kotlin.srcDir("src/androidCoverageTest/java")
    }
    android.testOptions.unitTests.isIncludeAndroidResources = true
    dependencies { testImplementation("org.robolectric:robolectric:4.18") }
    apply(plugin = "jacoco")
    extensions.configure<JacocoPluginExtension> { toolVersion = "0.8.14" }
    val data = layout.buildDirectory.file("jacoco/pong-android-debug.exec")
    tasks.withType<Test>().configureEach {
        if (name == "testDebugUnitTest") {
            jvmArgs(
                "--add-opens=java.base/java.lang=ALL-UNNAMED",
                "--add-opens=java.base/java.io=ALL-UNNAMED",
                "--add-opens=java.base/java.util=ALL-UNNAMED",
                "--add-opens=java.base/jdk.internal.access=ALL-UNNAMED",
            )
            extensions.configure<JacocoTaskExtension> {
                isIncludeNoLocationClasses = true
                includes = listOf("com.intrepion.pong.nativekotlin.*")
                setDestinationFile(data.get().asFile)
            }
        }
    }
    tasks.register<JacocoReport>("reportPongAndroidCoverage") {
        dependsOn("testDebugUnitTest")
        executionData(data.get().asFile)
        sourceDirectories.from("src/main/java")
        classDirectories.from(providers.provider {
            tasks.named("compileDebugKotlin").get().outputs.files.asFileTree.matching {
                include("**/com/intrepion/pong/nativekotlin/*.class")
            }
        })
        reports {
            xml.required.set(true)
            xml.outputLocation.set(layout.buildDirectory.file("reports/pong-android-coverage/android.xml"))
            html.required.set(false)
            csv.required.set(false)
        }
    }
}
