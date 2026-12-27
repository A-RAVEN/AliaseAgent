package com.aliasagent.mobile

import android.webkit.WebChromeClient.FileChooserParams
import java.util.Locale

internal object ImageSelection {
    enum class Kind {
        IMAGE,
        MEDIA,
    }

    private val allowedMediaTokens = setOf(
        "video/mp4",
        ".mp4",
        "audio/wav",
        "audio/x-wav",
        ".wav",
        "audio/flac",
        ".flac",
        "audio/mpeg",
        ".mp3",
        "audio/*",
        "video/*",
    )

    private fun validMode(mode: Int) =
        mode == FileChooserParams.MODE_OPEN || mode == FileChooserParams.MODE_OPEN_MULTIPLE

    fun classifyRequest(types: Array<String>, mode: Int): Kind? {
        if (!validMode(mode) || types.isEmpty()) return null
        val normalized = types.map { it.trim().lowercase(Locale.ROOT) }
        if (normalized.any { it.isEmpty() }) return null
        if (normalized.size == 1 && normalized[0] == "image/*") return Kind.IMAGE
        if (normalized.all { it in allowedMediaTokens }) return Kind.MEDIA
        return null
    }

    fun acceptsRequest(types: Array<String>, mode: Int) = classifyRequest(types, mode) != null

    fun acceptsResult(kind: Kind, scheme: String?, mimeType: String?): Boolean {
        if (scheme != "content" || mimeType.isNullOrBlank()) return false
        val mime = mimeType.trim().lowercase(Locale.ROOT)
        return when (kind) {
            Kind.IMAGE -> mime.startsWith("image/")
            Kind.MEDIA -> mime == "video/mp4" || mime.startsWith("audio/")
        }
    }

    fun acceptsResult(scheme: String?, mimeType: String?) =
        acceptsResult(Kind.IMAGE, scheme, mimeType)
}
