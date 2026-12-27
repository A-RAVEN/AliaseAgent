package com.aliasagent.mobile

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.net.http.SslError
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.webkit.CookieManager
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.RenderProcessGoneDetail
import android.webkit.SslErrorHandler
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject

class MainActivity : Activity() {
    private companion object {
        const val SCAN_REQUEST = 41
        const val IMAGE_REQUEST = 42
    }

    private val preferences by lazy { getSharedPreferences("connection", MODE_PRIVATE) }
    private val savedOrigin get() = PairingAddress.savedOrigin(preferences.getString("origin", null))
    private val handler = Handler(Looper.getMainLooper())
    private lateinit var body: FrameLayout
    private lateinit var panel: LinearLayout
    private lateinit var bar: LinearLayout
    private lateinit var hostLabel: TextView
    private var browser: WebView? = null
    // Keep the original page (including unsent drafts) until the new host is verified.
    private var previousPage: WebView? = null
    private var imageResult: ValueCallback<Array<Uri>>? = null
    private var imageRequestActive = false
    private var imageRequestKind: ImageSelection.Kind? = null
    private var scriptDialog: AlertDialog? = null
    private var origin: String? = null
    private var pendingInvite: String? = null
    private val forgetInvite = Runnable { pendingInvite = null }
    private var ready = false
    private var imeVisible = false
    private var webSwitch = false
    private var navigation = 0
    private var deadline = 0L
    private val timeout = Runnable { showFailure("暂时连不上电脑", "请重试原地址。如果电脑上「连接手机」的地址已变，请扫描新码。") }
    private val inspect = Runnable { browser?.let { checkPage(it) } }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // A recreated Activity has no surviving WebView ValueCallback, so never restore
        // a stale imageRequestActive flag that would permanently block future pickers.
        imageRequestActive = false
        imageRequestKind = null
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.rgb(17, 21, 33))
            if (Build.VERSION.SDK_INT >= 30) {
                window.setDecorFitsSystemWindows(false)
                setOnApplyWindowInsetsListener { view, insets ->
                    val safe = insets.getInsets(WindowInsets.Type.systemBars() or
                        WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
                    updateKeyboardVisibility(insets.isVisible(WindowInsets.Type.ime()))
                    view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
                    WindowInsets.CONSUMED
                }
            } else {
                fitsSystemWindows = true
                setOnApplyWindowInsetsListener { view, insets ->
                    // On API 26–29 adjustResize reports the keyboard above the stable navigation inset.
                    @Suppress("DEPRECATION")
                    updateKeyboardVisibility(insets.systemWindowInsetBottom > insets.stableInsetBottom)
                    view.onApplyWindowInsets(insets)
                }
            }
        }
        bar = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), 0, dp(4), 0)
        }
        hostLabel = text("", 14).apply { maxLines = 1 }
        bar.addView(hostLabel, LinearLayout.LayoutParams(0, -2, 1f))
        bar.addView(button("换电脑") { scan() })
        root.addView(bar, LinearLayout.LayoutParams(-1, dp(44)))
        body = FrameLayout(this)
        root.addView(body, LinearLayout.LayoutParams(-1, 0, 1f))
        panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(24), dp(20), dp(24), dp(20))
        }
        body.addView(panel, FrameLayout.LayoutParams(-1, -1))
        setContentView(root)
        val previous = savedOrigin
        if (previous != null) connect(previous, "$previous/") else welcome()
    }

    private fun updateKeyboardVisibility(visible: Boolean) {
        imeVisible = visible
        if (::bar.isInitialized && ready) bar.visibility = if (PairingAddress.showLegacyBar(webSwitch, visible)) View.VISIBLE else View.GONE
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density + 0.5f).toInt()
    private fun text(label: String, size: Int) = TextView(this).apply {
        text = label
        textSize = size.toFloat()
        setTextColor(Color.rgb(226, 232, 240))
    }
    private fun button(label: String, action: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setOnClickListener { action() }
    }

    private fun message(title: String, detail: String) {
        ready = false
        bar.visibility = View.GONE
        browser?.visibility = View.INVISIBLE
        panel.removeAllViews()
        panel.visibility = View.VISIBLE
        panel.addView(text(title, 23).apply { setTypeface(typeface, Typeface.BOLD) })
        panel.addView(text(detail, 15).apply {
            gravity = Gravity.CENTER
            setPadding(0, dp(12), 0, dp(20))
        })
    }

    private fun welcome() {
        message("连接 AliasAgent", "在电脑上打开「连接手机」，生成配对二维码。")
        panel.addView(button("扫码连接电脑") { scan() })
    }

    @Suppress("DEPRECATION")
    private fun scan() = startActivityForResult(Intent(this, ScannerActivity::class.java), SCAN_REQUEST)

    @Deprecated("Activity scanner and image selection results")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == IMAGE_REQUEST) {
            imageRequestActive = false
            val kind = imageRequestKind
            imageRequestKind = null
            val callback = imageResult
            imageResult = null
            if (callback != null) {
                val selection = if (resultCode == RESULT_OK && kind != null) selectedImages(data, kind) else null
                callback.onReceiveValue(selection)
            }
            return
        }
        if (requestCode != SCAN_REQUEST || resultCode != RESULT_OK) return
        val url = data?.getStringExtra(ScannerActivity.EXTRA_QR).orEmpty()
        val target = PairingAddress.fromInvitation(url)
        if (target == null) {
            Toast.makeText(this, "请扫描电脑「连接手机」生成的配对二维码", Toast.LENGTH_LONG).show()
        } else {
            handler.removeCallbacks(forgetInvite)
            pendingInvite = url
            handler.postDelayed(forgetInvite, 120_000)
            connect(target, url)
        }
    }

    private fun releaseBrowser() {
        handler.removeCallbacks(inspect)
        handler.removeCallbacks(timeout)
        cancelPageInteractions()
        browser?.let {
            body.removeView(it)
            it.stopLoading()
            it.destroy()
        }
        browser = null
    }

    private fun cancelPageInteractions() {
        scriptDialog?.cancel()
        imageRequestActive = false
        imageRequestKind = null
        val callback = imageResult
        imageResult = null
        callback?.onReceiveValue(null)
    }

    private fun selectedImages(data: Intent?, kind: ImageSelection.Kind): Array<Uri>? {
        val clip = data?.clipData
        val uris = if (clip == null) listOfNotNull(data?.data)
        else List(clip.itemCount) { clip.getItemAt(it).uri }.filterNotNull()
        // Only return system-picker results with an explicit read grant and a MIME type
        // matching the requested selection kind (image vs audio/video media).
        return uris.takeIf { selection ->
            selection.isNotEmpty() && selection.all { uri ->
                uri.scheme == "content" &&
                    checkUriPermission(uri, Process.myPid(), Process.myUid(),
                        Intent.FLAG_GRANT_READ_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED &&
                    runCatching { ImageSelection.acceptsResult(kind, uri.scheme, contentResolver.getType(uri)) }
                        .getOrDefault(false)
            }
        }?.toTypedArray()
    }

    private fun connecting(target: String) {
        message("正在连接电脑", target.removePrefix("https://"))
        panel.addView(button("取消") {
            forgetInvite.run()
            releaseBrowser()
            val previous = savedOrigin
            if (previous != null && previous != target) {
                connect(previous, "$previous/")
            } else {
                message("已取消连接", target.removePrefix("https://"))
                if (previous != null) panel.addView(button("重新连接") { connect(previous, "$previous/") })
                panel.addView(button("扫码连接电脑") { scan() })
            }
        })
    }

    private fun connect(target: String, url: String) {
        if (ready && target != origin && previousPage == null) {
            cancelPageInteractions()
            previousPage = browser
            previousPage?.let {
                it.visibility = View.INVISIBLE
                it.onPause()
                body.removeView(it)
            }
            browser = null
        }
        releaseBrowser()
        val original = previousPage
        if (target == savedOrigin && original != null && url == "$target/") {
            forgetInvite.run()
            previousPage = null
            origin = target
            browser = original
            body.addView(original, 0, FrameLayout.LayoutParams(-1, -1))
            original.onResume()
            connecting(target)
            armTimeout()
            checkPage(original)
            return
        }
        if (url != pendingInvite) forgetInvite.run()
        origin = target
        val page = WebView(this)
        browser = page
        page.isSaveEnabled = false
        page.setBackgroundColor(Color.rgb(17, 21, 33))
        page.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            cacheMode = WebSettings.LOAD_NO_CACHE
            setSupportMultipleWindows(true) // Popups are declined; chat source links navigate with a gesture.
            userAgentString += " AliasAgentAndroid/1 AliasAgentSwitch/1"
            if (packageName == "com.aliasagent.mobile.acceptance" && target == "https://aliasagent-fixture.cpolar.cn") {
                userAgentString += " AliasAgentEditorQA/1"
            }
        }
        CookieManager.getInstance().apply { setAcceptCookie(true); setAcceptThirdPartyCookies(page, false) }
        page.webViewClient = Client(target)
        page.webChromeClient = Chrome(target)
        body.addView(page, 0, FrameLayout.LayoutParams(-1, -1))
        connecting(target)
        armTimeout()
        page.loadUrl(url)
    }

    private inner class Chrome(private val target: String) : WebChromeClient() {
        private fun isActive(view: WebView) =
            browser === view && ready && PairingAddress.httpsOrigin(view.url.orEmpty()) == target

        @Suppress("DEPRECATION")
        override fun onShowFileChooser(
            webView: WebView,
            filePathCallback: ValueCallback<Array<Uri>>,
            fileChooserParams: FileChooserParams,
        ): Boolean {
            val mode = fileChooserParams.mode
            val kind = ImageSelection.classifyRequest(fileChooserParams.acceptTypes, mode)
            if (!isActive(webView) || !hasWindowFocus() || imageRequestActive || kind == null) {
                filePathCallback.onReceiveValue(null)
                return true
            }
            val intent = Intent(Intent.ACTION_GET_CONTENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                if (kind == ImageSelection.Kind.IMAGE) {
                    type = "image/*"
                } else {
                    type = "*/*"
                    putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("video/mp4", "audio/*"))
                }
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, mode == FileChooserParams.MODE_OPEN_MULTIPLE)
            }
            imageResult = filePathCallback
            imageRequestActive = true
            imageRequestKind = kind
            try {
                startActivityForResult(intent, IMAGE_REQUEST)
            } catch (_: ActivityNotFoundException) {
                imageRequestActive = false
                imageRequestKind = null
                imageResult = null
                filePathCallback.onReceiveValue(null)
                Toast.makeText(
                    this@MainActivity,
                    if (kind == ImageSelection.Kind.IMAGE) "未找到可选择图片的应用" else "未找到可选择音视频的应用",
                    Toast.LENGTH_SHORT,
                ).show()
            }
            return true
        }

        private fun showScriptDialog(
            view: WebView, url: String, message: String, result: JsResult,
            cancellable: Boolean, input: EditText? = null, accept: () -> Unit = { result.confirm() },
        ): Boolean {
            if (!isActive(view) || !hasWindowFocus() || PairingAddress.httpsOrigin(url) != target ||
                scriptDialog != null) {
                result.cancel()
                return true
            }
            scriptDialog = AlertDialog.Builder(this@MainActivity)
                .setTitle(target.removePrefix("https://"))
                .setMessage(message)
                .setPositiveButton(android.R.string.ok) { _, _ -> accept() }
                .setOnCancelListener { result.cancel() }
                .apply {
                    if (cancellable) setNegativeButton(android.R.string.cancel) { _, _ -> result.cancel() }
                    if (input != null) setView(input)
                }
                .create().apply {
                    setOnDismissListener { if (scriptDialog === this) scriptDialog = null }
                    show()
                }
            return true
        }

        override fun onJsAlert(view: WebView, url: String, message: String, result: JsResult): Boolean =
            showScriptDialog(view, url, message, result, false)

        override fun onJsConfirm(view: WebView, url: String, message: String, result: JsResult): Boolean =
            showScriptDialog(view, url, message, result, true)

        override fun onJsPrompt(
            view: WebView, url: String, message: String, defaultValue: String?, result: JsPromptResult,
        ): Boolean {
            val input = EditText(this@MainActivity).apply {
                setSingleLine()
                setText(defaultValue)
                selectAll()
            }
            return showScriptDialog(view, url, message, result, true, input) { result.confirm(input.text.toString()) }
        }
    }

    private fun armTimeout() {
        deadline = SystemClock.uptimeMillis() + 30_000
        handler.removeCallbacks(timeout)
        handler.postAtTime(timeout, deadline)
    }

    private fun showFailure(title: String, detail: String, needsScan: Boolean = false) {
        releaseBrowser()
        message(title, detail)
        val target = origin
        if (needsScan) forgetInvite.run()
        if (!needsScan && target != null) panel.addView(button("重试连接") { connect(target, pendingInvite ?: "$target/") })
        panel.addView(button("扫码连接电脑") { scan() })
        PairingAddress.previousComputer(savedOrigin, target)?.let { previous ->
            panel.addView(button("返回原电脑") { connect(previous, "$previous/") })
        }
    }

    private inner class Client(private val target: String) : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            if (!request.isForMainFrame) return false
            val current = browser === view && ready
            if (request.url.toString() == "$target/.aliasagent/switch-computer") {
                if (PairingAddress.canScan(target, view.url.orEmpty(), current && webSwitch,
                        request.hasGesture(), request.isRedirect)) scan()
                return true
            }
            // Only the paired acceptance bundle can request the system IME after CLI focus.
            // No text, keystrokes or selectors cross this boundary.
            if (request.url.toString() == "$target/.aliasagent/editor-keyboard" &&
                packageName == "com.aliasagent.mobile.acceptance" && target == "https://aliasagent-fixture.cpolar.cn") {
                if (current && !request.isRedirect && PairingAddress.httpsOrigin(view.url.orEmpty()) == target) {
                    view.post {
                        if (browser === view && ready && hasWindowFocus() && view.isShown &&
                            PairingAddress.httpsOrigin(view.url.orEmpty()) == target) {
                            view.requestFocus()
                            val keyboard = getSystemService(android.view.inputmethod.InputMethodManager::class.java)
                            keyboard?.showSoftInput(view, 0)
                        }
                    }
                }
                return true
            }
            val navigation = PairingAddress.mainFrameNavigation(
                target, request.url.toString(),
                current && request.hasGesture() && !request.isRedirect,
                readyForInvitationHandoff =
                    current && PairingAddress.httpsOrigin(view.url.orEmpty()) == target
            )
            if (navigation == PairingAddress.Navigation.STAY) return false
            if (navigation == PairingAddress.Navigation.EXTERNAL) {
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, request.url).addCategory(Intent.CATEGORY_BROWSABLE))
                } catch (_: ActivityNotFoundException) {
                    Toast.makeText(this@MainActivity, "未找到可打开链接的浏览器", Toast.LENGTH_SHORT).show()
                }
            } else if (!ready && browser === view) {
                handler.post {
                    if (browser === view && !ready) showFailure("入口跳转到了其他地址", "请确认电脑上的移动访问已就绪。")
                }
            }
            return true
        }

        override fun onPageStarted(view: WebView, url: String, favicon: android.graphics.Bitmap?) {
            if (browser !== view) return
            cancelPageInteractions()
            navigation++
            if (PairingAddress.httpsOrigin(url) != target) {
                showFailure("无法打开此入口", "请检查电脑上的移动访问地址。")
                return
            }
            connecting(target)
            armTimeout()
        }

        override fun onPageFinished(view: WebView, url: String) {
            if (browser === view && PairingAddress.httpsOrigin(url) == target) checkPage(view)
        }

        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            if (browser === view && request.isForMainFrame) timeout.run()
        }
        override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, error: WebResourceResponse) {
            if (browser === view && request.isForMainFrame) timeout.run()
        }
        override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) {
            handler.cancel()
            if (browser === view && PairingAddress.httpsOrigin(error.url) == target) {
                showFailure("连接证书无效", "请检查电脑入口及手机时间。")
            }
        }
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            if (previousPage === view) {
                previousPage = null
                view.destroy()
            } else if (browser === view) {
                showFailure("聊天页面已关闭", "重新连接即可打开原电脑。")
            }
            return true
        }
    }

    private fun checkPage(view: WebView) {
        val target = origin ?: return
        if (PairingAddress.httpsOrigin(view.url.orEmpty()) != target) return
        val currentNavigation = navigation
        val script = """location.origin === ${JSONObject.quote(target)}
            ? [location.pathname, document.documentElement.dataset.aliasagentMobile || ''].join(':')
              + (document.documentElement.dataset.aliasagentSwitch === '1' ? ':switch' : '') : ''"""
        view.evaluateJavascript(script) { result ->
            if (browser !== view || navigation != currentNavigation ||
                PairingAddress.httpsOrigin(view.url.orEmpty()) != target) return@evaluateJavascript
            when (result) {
                "\"/:ready\"", "\"/:ready:switch\"" -> {
                    webSwitch = result == "\"/:ready:switch\""
                    handler.removeCallbacksAndMessages(null)
                    forgetInvite.run()
                    if (!ready) view.clearHistory()
                    previousPage?.destroy()
                    previousPage = null
                    ready = true
                    preferences.edit().putString("origin", target).apply()
                    CookieManager.getInstance().flush()
                    panel.visibility = View.GONE
                    // Keep the original way to switch computers when paired with an older Web UI.
                    bar.visibility = if (PairingAddress.showLegacyBar(webSwitch, imeVisible)) View.VISIBLE else View.GONE
                    hostLabel.text = target.removePrefix("https://")
                    view.visibility = View.VISIBLE
                }
                "\"/pair:unauthorized\"" -> showFailure("需要重新配对", "请在电脑上生成新二维码，再用本应用扫码。", true)
                "\"/pair:offline\"" -> timeout.run()
                else -> if (!ready && SystemClock.uptimeMillis() < deadline) {
                    handler.removeCallbacks(inspect)
                    handler.postDelayed(inspect, 250)
                }
            }
        }
    }

    @Deprecated("Android back navigation")
    override fun onBackPressed() {
        val view = browser
        val previous = savedOrigin
        if (!ready || view == null) {
            if (previous != null && PairingAddress.previousComputer(previous, origin) != null) connect(previous, "$previous/")
            else moveTaskToBack(true)
            return
        }
        val dispatchBack = "window.dispatchEvent(new Event('aliasagent:back', {cancelable:true}))"
        view.evaluateJavascript(dispatchBack) { unhandled ->
            if (view !== browser || !ready) return@evaluateJavascript
            if (unhandled == "true") moveTaskToBack(true)
        }
    }

    override fun onPause() {
        browser?.onPause()
        super.onPause()
    }
    override fun onResume() {
        super.onResume()
        browser?.onResume()
    }
    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
    }
    override fun onDestroy() {
        previousPage?.destroy()
        previousPage = null
        releaseBrowser()
        handler.removeCallbacksAndMessages(null)
        forgetInvite.run()
        super.onDestroy()
    }
}
