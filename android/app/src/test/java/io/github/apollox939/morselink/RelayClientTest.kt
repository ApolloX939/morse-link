package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.ServerMessage
import io.github.apollox939.morselink.core.Symbol
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Runs the client against the real Rust server. */
class RelayClientTest {
    private val scope = CoroutineScope(Dispatchers.Default)
    private val servers = mutableListOf<Process>()

    @After
    fun stop() {
        scope.cancel()
        servers.forEach { it.destroyForcibly().waitFor() }
    }

    /** Starts a server and returns its URL. */
    private fun startServer(address: String = "127.0.0.1:0"): String {
        val server = ProcessBuilder(System.getProperty("morse.server"), address)
            .redirectErrorStream(true).start()
        servers += server
        return server.inputStream.bufferedReader().readLine().substringAfter("on ")
    }

    private inner class Phone(url: String, callsign: String) {
        val heard = Channel<ServerMessage>(Channel.UNLIMITED)
        val client = RelayClient(retryAfter = 100.milliseconds) { heard.trySend(it) }
        val job = scope.launch { client.run(url, callsign, "lobby") }

        suspend fun online() = client.link.first { it is Link.Online }
    }

    private fun test(block: suspend () -> Unit) = runBlocking { withTimeout(20.seconds) { block() } }

    @Test
    fun `phones hear each other through the server`() = test {
        val url = startServer()
        val a = Phone(url, "A").apply { online() }
        val b = Phone(url, "B").apply { online() }
        assertEquals(ServerMessage.Joined("lobby", emptyList()), a.heard.receive())
        assertEquals(ServerMessage.Joined("lobby", listOf("A")), b.heard.receive())
        assertEquals(ServerMessage.PeerJoined("B"), a.heard.receive())

        a.client.send(Symbol.DAH, 60u)
        assertEquals(ServerMessage.Signal("A", Symbol.DAH, 60u), b.heard.receive())

        b.job.cancel()
        assertEquals(ServerMessage.PeerLeft("B"), a.heard.receive())
        b.client.link.first { it == Link.Offline }
    }

    @Test
    fun `a taken callsign is reported`() = test {
        val url = startServer()
        Phone(url, "A").online()
        val copy = Phone(url, "A")
        val link = copy.client.link.first { it is Link.Retrying } as Link.Retrying
        assertTrue(link.reason, "already in use" in link.reason)
    }

    @Test
    fun `reconnects after the server restarts`() = test {
        val url = startServer()
        val a = Phone(url, "A").apply { online() }
        servers.single().destroyForcibly().waitFor()
        a.client.link.first { it is Link.Retrying }
        startServer(url.removePrefix("ws://").removeSuffix("/ws"))
        a.online()
    }
}
