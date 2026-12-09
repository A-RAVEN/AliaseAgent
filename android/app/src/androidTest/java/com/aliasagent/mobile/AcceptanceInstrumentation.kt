package com.aliasagent.mobile

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import android.webkit.WebView
import java.io.File

/** Runs the WebView acceptance fixture without requiring a physical QR camera feed. */
class AcceptanceInstrumentation : Instrumentation() {
    override fun onCreate(arguments: Bundle?) {
        super.onCreate(arguments)
        start()
    }

    override fun onStart() {
        val invitationFile = File(targetContext.filesDir, "acceptance-invitation")
        val invitation = invitationFile.readText()
        check(invitationFile.delete())
        runOnMainSync { WebView.setWebContentsDebuggingEnabled(true) }
        val activity = startActivitySync(
            Intent(targetContext, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ) as MainActivity
        val scannerResult = MainActivity::class.java.getDeclaredMethod(
            "onActivityResult",
            Int::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
            Intent::class.java,
        ).apply { isAccessible = true }
        runOnMainSync {
            scannerResult.invoke(
                activity,
                41,
                Activity.RESULT_OK,
                Intent().putExtra("qr", invitation),
            )
        }
        // The host keeps this instrumentation alive through the WebView assertions.
    }
}
