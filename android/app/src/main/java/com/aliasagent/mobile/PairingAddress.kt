package com.aliasagent.mobile

import java.net.URI
import java.util.Locale

/** Persist only the canonical HTTPS origin. A pairing URL carries a one-use credential. */
internal object PairingAddress {
    private val tunnelHost = Regex("""(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+cpolar\.(?:cn|top|io|net|com)""")
    private val invitation = Regex("[A-Za-z0-9_-]{43}")

    fun httpsOrigin(url: String): String? {
        val uri = runCatching { URI(url) }.getOrNull() ?: return null
        val host = uri.host?.lowercase(Locale.ROOT) ?: return null
        if (!uri.scheme.equals("https", ignoreCase = true) || uri.rawUserInfo != null) return null
        if (uri.rawAuthority.lowercase(Locale.ROOT) !in setOf(host, "$host:443")) return null
        return "https://$host"
    }

    fun savedOrigin(value: String?): String? {
        if (value == null || httpsOrigin(value) != value) return null
        return value.takeIf { tunnelHost.matches(it.removePrefix("https://")) }
    }

    fun fromInvitation(value: String): String? {
        if (value.length > 512) return null
        val origin = savedOrigin(httpsOrigin(value)) ?: return null
        val uri = URI(value)
        return origin.takeIf {
            uri.rawPath == "/pair" && uri.rawQuery == null && invitation.matches(uri.rawFragment.orEmpty())
        }
    }

    fun canScan(target: String, page: String, active: Boolean, gesture: Boolean, redirect: Boolean) =
        active && gesture && !redirect && savedOrigin(target) != null && httpsOrigin(page) == target

    fun previousComputer(saved: String?, candidate: String?): String? =
        savedOrigin(saved)?.takeIf { it != candidate }

    fun showLegacyBar(webSwitch: Boolean, imeVisible: Boolean) = !webSwitch && !imeVisible

    enum class Navigation { STAY, EXTERNAL, BLOCK }

    fun mainFrameNavigation(
        target: String,
        url: String,
        userClick: Boolean,
        readyForInvitationHandoff: Boolean = false
    ): Navigation {
        val uri = runCatching { URI(url) }.getOrNull() ?: return Navigation.BLOCK
        if (uri.rawFragment != null && uri.normalize().path?.trimEnd('/') == "/pair") {
            // Use the browser's separate device authorization. The existing
            // WebView must never consume a link generated for another client.
            return if (readyForInvitationHandoff && userClick && fromInvitation(url) == target) {
                Navigation.EXTERNAL
            } else {
                Navigation.BLOCK
            }
        }
        if (httpsOrigin(url) == target) return Navigation.STAY
        if (!userClick) return Navigation.BLOCK
        if (!uri.scheme.equals("https", true) || uri.host == null || uri.rawUserInfo != null) return Navigation.BLOCK
        return Navigation.EXTERNAL
    }
}
