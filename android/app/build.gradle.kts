import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.aliasagent.mobile"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.aliasagent.mobile"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "1.0.0"
        testInstrumentationRunner = "com.aliasagent.mobile.AcceptanceInstrumentation"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // Flutter's host tests may regenerate this file in the shared workspace.
    sourceSets.named("main") {
        java.exclude("io/flutter/plugins/GeneratedPluginRegistrant.java")
    }

    // Opt in with the public CA of a disposable, loopback-only test fixture.
    fun addAcceptanceBuild(type: String, packageSuffix: String, caPath: String) {
        buildTypes.create(type) {
            initWith(buildTypes.getByName("debug"))
            applicationIdSuffix = packageSuffix
            matchingFallbacks += "debug"
        }
        val caFile = file(caPath)
        val resDir = layout.buildDirectory.dir("generated/mobileAcceptance/$type/res")
        val output = resDir.map { it.file("raw/fixture_ca.der") }
        val variant = type.replaceFirstChar { it.uppercase() }
        val prepareCa = tasks.register("prepare${variant}Ca") {
            inputs.file(caFile)
            outputs.file(output)
            doLast {
                val certificate = caFile.inputStream().use {
                    CertificateFactory.getInstance("X.509").generateCertificate(it) as X509Certificate
                }
                certificate.checkValidity()
                require(certificate.basicConstraints >= 0) { "Expected a test CA certificate" }
                val dest = output.get().asFile
                dest.parentFile.mkdirs()
                dest.writeBytes(certificate.encoded)
            }
        }
        sourceSets.named(type) { res.srcDir(resDir) }
        tasks.matching { it.name == "pre${variant}Build" }.configureEach { dependsOn(prepareCa) }
    }
    providers.gradleProperty("aliasagentAcceptanceCa").orNull?.let { caPath ->
        addAcceptanceBuild("acceptance", ".acceptance", caPath)
    }
    providers.gradleProperty("aliasagentDualAcceptanceCa").orNull?.let { caPath ->
        addAcceptanceBuild("acceptanceDual", ".acceptance.dual", caPath)
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    testImplementation("junit:junit:4.13.2")
}
