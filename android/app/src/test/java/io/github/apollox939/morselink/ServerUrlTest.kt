package io.github.apollox939.morselink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ServerUrlTest {
    @Test
    fun `a bare host gets the default port and path`() {
        assertEquals("ws://192.168.1.5:7373/ws", serverUrl(" 192.168.1.5 "))
        assertEquals("ws://morse.example:9000/ws", serverUrl("morse.example:9000"))
    }

    @Test
    fun `a full address is kept`() {
        assertEquals("wss://morse.example/ws", serverUrl("wss://morse.example"))
        assertEquals("wss://morse.example/ws", serverUrl("wss://morse.example/"))
        assertEquals("ws://morse.example:81/relay", serverUrl("ws://morse.example:81/relay"))
    }

    @Test
    fun `nonsense is rejected`() {
        for (input in listOf("", "  ", "http://morse.example", "ws://", "two words", "host:99999")) {
            assertNull(input, serverUrl(input))
        }
    }
}
