package com.aliasagent.mobile

import android.webkit.WebChromeClient.FileChooserParams
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ImageSelectionTest {
    @Test
    fun allowsImageAttachmentsAndAvatars() {
        val images = arrayOf("image/*")
        assertTrue(ImageSelection.acceptsRequest(images, FileChooserParams.MODE_OPEN))
        assertTrue(ImageSelection.acceptsRequest(images, FileChooserParams.MODE_OPEN_MULTIPLE))
        assertEquals(ImageSelection.Kind.IMAGE, ImageSelection.classifyRequest(images, FileChooserParams.MODE_OPEN))
        assertFalse(ImageSelection.acceptsRequest(images, FileChooserParams.MODE_SAVE))
        assertFalse(ImageSelection.acceptsRequest(arrayOf("*/*"), FileChooserParams.MODE_OPEN))
        assertFalse(ImageSelection.acceptsRequest(arrayOf("image/*", "text/plain"), FileChooserParams.MODE_OPEN))
        assertFalse(ImageSelection.acceptsRequest(arrayOf(""), FileChooserParams.MODE_OPEN))
        assertFalse(ImageSelection.acceptsRequest(emptyArray(), FileChooserParams.MODE_OPEN))
    }

    @Test
    fun allowsAudioAndVideoUploadsWithoutOpeningArbitraryFiles() {
        val media = arrayOf("video/mp4", ".mp4", ".wav", ".flac", ".mp3")
        assertTrue(ImageSelection.acceptsRequest(media, FileChooserParams.MODE_OPEN))
        assertEquals(ImageSelection.Kind.MEDIA, ImageSelection.classifyRequest(media, FileChooserParams.MODE_OPEN))
        assertEquals(ImageSelection.Kind.MEDIA, ImageSelection.classifyRequest(arrayOf(" VIDEO/MP4 ", " .WAV "), FileChooserParams.MODE_OPEN))
        assertNull(ImageSelection.classifyRequest(arrayOf("video/mp4", "text/plain"), FileChooserParams.MODE_OPEN))
        assertNull(ImageSelection.classifyRequest(arrayOf("image/*", "video/mp4"), FileChooserParams.MODE_OPEN))
    }

    @Test
    fun rejectsFilesAndNonImageProviderResults() {
        assertTrue(ImageSelection.acceptsResult("content", "image/png"))
        assertFalse(ImageSelection.acceptsResult("file", "image/png"))
        assertFalse(ImageSelection.acceptsResult("https", "image/png"))
        assertFalse(ImageSelection.acceptsResult("content", "application/octet-stream"))
        assertFalse(ImageSelection.acceptsResult("content", null))
        assertFalse(ImageSelection.acceptsResult(ImageSelection.Kind.IMAGE, "content", "video/mp4"))
    }

    @Test
    fun validatesMediaResultMimeTypesByCategory() {
        assertTrue(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "content", "video/mp4"))
        assertTrue(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "content", "audio/wav"))
        assertTrue(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "content", "audio/x-wav"))
        assertTrue(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "content", "audio/flac"))
        assertTrue(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "content", "audio/mpeg"))
        assertFalse(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "content", "image/png"))
        assertFalse(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "file", "video/mp4"))
        assertFalse(ImageSelection.acceptsResult(ImageSelection.Kind.MEDIA, "content", "application/octet-stream"))
    }
}
