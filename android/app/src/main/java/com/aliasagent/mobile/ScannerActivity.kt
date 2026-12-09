package com.aliasagent.mobile

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowManager
import android.widget.Button
import android.widget.LinearLayout
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.CameraPreview
import com.journeyapps.barcodescanner.DecoratedBarcodeView
import com.journeyapps.barcodescanner.DefaultDecoderFactory

class ScannerActivity : Activity() {
    private lateinit var scanner: DecoratedBarcodeView
    private var resumed = false
    private var completed = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        setResult(RESULT_CANCELED)

        scanner = DecoratedBarcodeView(this).apply {
            isSaveEnabled = false
            setStatusText(getString(R.string.scan_instructions))
            barcodeView.decoderFactory = DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE))
            barcodeView.addStateListener(object : CameraPreview.StateListener {
                override fun previewSized() = Unit
                override fun previewStarted() = Unit
                override fun previewStopped() = Unit
                override fun cameraClosed() = Unit

                override fun cameraError(error: Exception) {
                    if (resumed && !isFinishing && !completed) {
                        completed = true
                        AlertDialog.Builder(this@ScannerActivity)
                            .setMessage(R.string.scan_camera_error)
                            .setPositiveButton(android.R.string.ok) { _, _ -> finish() }
                            .setOnCancelListener { finish() }
                            .show()
                    }
                }
            })
        }

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(scanner, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            addView(Button(context).apply {
                setText(R.string.scan_cancel)
                setOnClickListener { finish() }
            }, LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ))
            if (Build.VERSION.SDK_INT >= 30) {
                setOnApplyWindowInsetsListener { view, insets ->
                    val bars = insets.getInsets(
                        WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()
                    )
                    view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
                    insets
                }
            }
        }
        setContentView(root)

        if (!packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) {
            AlertDialog.Builder(this)
                .setMessage(R.string.scan_camera_error)
                .setPositiveButton(android.R.string.ok) { _, _ -> finish() }
                .setOnCancelListener { finish() }
                .show()
            return
        }

        scanner.decodeContinuous { result ->
            val qr = result.text ?: return@decodeContinuous
            if (resumed && !isFinishing && !completed) {
                completed = true
                setResult(RESULT_OK, Intent().putExtra(EXTRA_QR, qr))
                finish()
            }
        }
        if (!hasCameraPermission() && savedInstanceState == null) requestCameraPermission()
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        resumeScannerIfAllowed()
    }

    override fun onPause() {
        resumed = false
        scanner.pause()
        super.onPause()
    }

    private fun hasCameraPermission(): Boolean =
        checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    private fun requestCameraPermission() {
        requestPermissions(arrayOf(Manifest.permission.CAMERA), REQUEST_CAMERA)
    }

    private fun resumeScannerIfAllowed() {
        if (resumed && !completed && hasCameraPermission() &&
            packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)
        ) {
            scanner.resume()
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != REQUEST_CAMERA || isFinishing) return
        if (hasCameraPermission()) {
            resumeScannerIfAllowed()
            return
        }
        if (grantResults.isEmpty()) {
            finish()
            return
        }

        val canRetry = shouldShowRequestPermissionRationale(Manifest.permission.CAMERA)
        val dialog = AlertDialog.Builder(this)
            .setNegativeButton(android.R.string.cancel) { _, _ -> finish() }
            .setOnCancelListener { finish() }
        if (canRetry) {
            dialog.setMessage(R.string.scan_permission_required)
                .setPositiveButton(R.string.scan_retry) { _, _ -> requestCameraPermission() }
        } else {
            dialog.setMessage(R.string.scan_permission_settings)
                .setPositiveButton(R.string.scan_settings) { _, _ ->
                    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.fromParts("package", packageName, null)))
                    finish()
                }
        }
        dialog.show()
    }

    companion object {
        const val EXTRA_QR = "qr"
        private const val REQUEST_CAMERA = 1
    }
}
