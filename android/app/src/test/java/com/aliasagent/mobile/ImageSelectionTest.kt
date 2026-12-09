package com.aliasagent.mobile

import android.webkit.WebChromeClient.FileChooserParams
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ImageSelectionTest {
    @Test
    fun allowsImageAttachmentsAndAvatars() {
        val images = arrayOf("image/*")
        assertTrue(ImageSelection.acceptsRequest(images, FileChooserParams.MODE_OPEN))
        assertTrue(ImageSelection.acceptsRequest(images, FileChooserParams.MODE_OPEN_MULTIPLE))
        assertFalse(ImageSelection.acceptsRequest(images, FileChooserParams.MODE_SAVE))
        assertFalse(ImageSelection.acceptsRequest(arrayOf("*/*"), FileChooserParams.MODE_OPEN))
        assertFalse(ImageSelection.acceptsRequest(arrayOf("image/*", "text/plain"), FileChooserParams.MODE_OPEN))
        assertFalse(ImageSelection.acceptsRequest(emptyArray(), FileChooserParams.MODE_OPEN))
    }

    @Test
    fun rejectsFilesAndNonImageProviderResults() {
        assertTrue(ImageSelection.acceptsResult("content", "image/png"))
        assertFalse(ImageSelection.acceptsResult("file", "image/png"))
        assertFalse(ImageSelection.acceptsResult("https", "image/png"))
        assertFalse(ImageSelection.acceptsResult("content", "application/octet-stream"))
        assertFalse(ImageSelection.acceptsResult("content", null))
    }
}
