package com.aliasagent.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PairingAddressTest {
    @Test fun scannerRequiresActiveVerifiedPageWithGesture() {
        val here = "https://demo.cpolar.cn"
        val other = "https://other.cpolar.cn"
        assertEquals(true, PairingAddress.canScan(here, "$here/", true, true, false))
        assertEquals(false, PairingAddress.canScan(here, other, true, true, false))
        assertEquals(false, PairingAddress.canScan(here, here, true, false, false))
        assertEquals(false, PairingAddress.canScan(here, here, false, true, false))
        assertEquals(false, PairingAddress.canScan(here, here, true, true, true))
        assertEquals(here, PairingAddress.previousComputer(here, other))
        assertNull(PairingAddress.previousComputer(here, here))
        assertNull(PairingAddress.previousComputer(null, other))
        assertEquals(false, PairingAddress.showLegacyBar(true, true))
        assertEquals(false, PairingAddress.showLegacyBar(true, false))
        assertEquals(true, PairingAddress.showLegacyBar(false, false))
        assertEquals(false, PairingAddress.showLegacyBar(false, true))
    }
    @Test fun dualFixtureDomainsRemainDistinctNativeOrigins() {
        val primary = "https://aliasagent-fixture.cpolar.cn"
        val secondary = "https://aliasagent-fixture-second.cpolar.cn"
        val fragment = "a".repeat(43)
        assertEquals(primary, PairingAddress.fromInvitation("$primary/pair#$fragment"))
        assertEquals(secondary, PairingAddress.fromInvitation("$secondary:443/pair#$fragment"))
        assertNull(PairingAddress.fromInvitation("$secondary:19462/pair#$fragment"))
        assertEquals(PairingAddress.Navigation.BLOCK,
            PairingAddress.mainFrameNavigation(primary, "$secondary/pair#$fragment", true))
    }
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

    @Test fun onlyReadyGestureMayHandOffSameOriginInvitation() {
        val origin = "https://demo.cpolar.cn"
        val invite = "$origin/pair#$code"
        fun route(url: String, clicked: Boolean = true, ready: Boolean = true) =
            PairingAddress.mainFrameNavigation(origin, url, clicked, ready)

        assertEquals(PairingAddress.Navigation.EXTERNAL, route(invite))
        assertEquals(PairingAddress.Navigation.BLOCK, route(invite, clicked = false))
        assertEquals(PairingAddress.Navigation.BLOCK, route(invite, ready = false))
        for (url in listOf("https://other.cpolar.cn/pair#$code", "http://demo.cpolar.cn/pair#$code",
            "$origin/pair?test=1#$code", "$origin/pair#short", "$origin/pair/#$code",
            "https://other.cpolar.cn/%70air#$code", "https://other.cpolar.cn/x/../pair#$code",
            "https://demo.cpolar.cn:444/pair#$code")) {
            assertEquals(PairingAddress.Navigation.BLOCK, route(url))
        }
        assertEquals(PairingAddress.Navigation.STAY, route("$origin/pair", clicked = false, ready = false))
        assertEquals(PairingAddress.Navigation.STAY, route("$origin/article#section"))
        assertEquals(PairingAddress.Navigation.EXTERNAL, route("https://example.org/article#section"))
    }
}
