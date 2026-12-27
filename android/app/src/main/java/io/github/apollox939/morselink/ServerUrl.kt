package io.github.apollox939.morselink

import java.net.URI
import java.net.URISyntaxException

private const val DEFAULT_PORT = 7373

/** Completes what the user typed into a WebSocket URL, or returns null if it can't be one. */
fun serverUrl(input: String): String? {
    val text = input.trim()
    val isBareHost = "://" !in text
    val uri = try {
        URI(if (isBareHost) "ws://$text" else text)
    } catch (_: URISyntaxException) {
        return null
    }
    val host = uri.host
    if (host == null || uri.scheme !in setOf("ws", "wss") || uri.port > 65535) return null

    val port = when {
        uri.port != -1 -> ":${uri.port}"
        isBareHost -> ":$DEFAULT_PORT"
        else -> ""
    }
    val path = uri.path.takeUnless { it.isEmpty() || it == "/" } ?: "/ws"
    return "${uri.scheme}://$host$port$path"
}
