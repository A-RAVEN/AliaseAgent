package com.aliasagent.mobile

import android.webkit.WebChromeClient.FileChooserParams

internal object ImageSelection {
    fun acceptsRequest(types: Array<String>, mode: Int) =
        types.size == 1 && types[0] == "image/*" &&
            (mode == FileChooserParams.MODE_OPEN || mode == FileChooserParams.MODE_OPEN_MULTIPLE)

    fun acceptsResult(scheme: String?, mimeType: String?) =
        scheme == "content" && mimeType?.startsWith("image/") == true
}
