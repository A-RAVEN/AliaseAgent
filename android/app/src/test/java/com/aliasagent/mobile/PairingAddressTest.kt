package com.aliasagent.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PairingAddressTest {
    private val code = "a".repeat(43)

    @Test fun fixedAndDynamicOrigins() {
        assertEquals("https://demo.cpolar.cn", PairingAddress.fromInvitation("https://DEMO.cpolar.cn:443/pair#$code"))
        assertEquals("https://abc.r68.cpolar.top", PairingAddress.fromInvitation("https://abc.r68.cpolar.top/pair#$code"))
        assertNull(PairingAddress.savedOrigin("https://demo.cpolar.cn/pair#$code"))
    }

    @Test fun rejectsUntrustedAndMalformedInput() {
        listOf("http://demo.cpolar.cn", "https://cpolar.cn", "https://demo.cpolar.cn.example.org",
            "https://me@demo.cpolar.cn", "https://demo.cpolar.cn:444", "https://demo.cpolar.cn:",
            "https://demo.cpolar.cn%2f.evil.test", "file://demo.cpolar.cn", "https://localhost"
        ).forEach { assertNull(it, PairingAddress.fromInvitation("$it/pair#$code")) }
        listOf("/pair/", "/pair?x=1", "/x/../pair", "/%70air").forEach {
            assertNull(PairingAddress.fromInvitation("https://demo.cpolar.cn$it#$code"))
        }
        listOf("", "short", "$code=", "%20$code").forEach {
            assertNull(PairingAddress.fromInvitation("https://demo.cpolar.cn/pair#$it"))
        }
    }

    @Test fun mainFrameFollowsOnlyItsOriginAndHandsOffUserLinks() {
        val origin = "https://demo.cpolar.cn"
        fun route(url: String, userClick: Boolean) = PairingAddress.mainFrameNavigation(origin, url, userClick)
        assertEquals(PairingAddress.Navigation.STAY, route("$origin/pair", false))
        assertEquals(PairingAddress.Navigation.EXTERNAL, route("https://example.org/article", true))
        for (url in listOf("https://example.org/article", "https://demo.cpolar.cn.other.test/", "https://demo.cpolar.cn:8443/")) {
            assertEquals(PairingAddress.Navigation.BLOCK, route(url, false))
        }
        for (url in listOf("file:///sdcard/a", "content://photos/1", "intent://app", "http://example.org/",
            "https://other.cpolar.cn/pair#$code")) {
            assertEquals(PairingAddress.Navigation.BLOCK, route(url, true))
        }
    }
}
