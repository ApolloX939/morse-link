package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.Handshake
import io.github.apollox939.morselink.core.ProtocolException
import io.github.apollox939.morselink.core.SecureChannel
import io.github.apollox939.morselink.core.ServerMessage
import io.github.apollox939.morselink.core.Symbol
import io.github.apollox939.morselink.core.joinMessage
import io.github.apollox939.morselink.core.parseServerMessage
import io.github.apollox939.morselink.core.signalMessage
import java.time.Duration as JavaDuration
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString

/** State of the connection to the server. */
sealed interface Link {
    data object Offline : Link
    data object Connecting : Link
    data object Online : Link
    data class Retrying(val reason: String) : Link
}

/** An encrypted connection. */
private class SecureSocket(private val socket: WebSocket, private val channel: SecureChannel) {
    /** Messages must go out in the order they were encrypted. */
    @Synchronized
    fun send(text: String) {
        socket.send(channel.encrypt(text).toByteString())
    }

    fun open(sealed: ByteString): String = channel.decrypt(sealed.toByteArray())
}

/** Stays connected to one channel on the relay server that has the key [serverKey]. */
class RelayClient(
    private val serverKey: String,
    private val retryAfter: Duration = 3.seconds,
    private val onMessage: (ServerMessage) -> Unit,
) {
    // Pings reveal a dead connection that would otherwise look idle.
    private val http = OkHttpClient.Builder().pingInterval(JavaDuration.ofSeconds(15)).build()
    private val state = MutableStateFlow<Link>(Link.Offline)

    /** Set only while in a channel. */
    @Volatile
    private var joined: SecureSocket? = null

    val link: StateFlow<Link> = state.asStateFlow()

    /** Connects, and reconnects after any failure, until canceled. */
    @Throws(ProtocolException::class)
    suspend fun run(url: String, callsign: String, channel: String) {
        val join = joinMessage(callsign, channel)
        try {
            while (true) {
                state.value = Link.Connecting
                state.value = Link.Retrying(session(url, join))
                delay(retryAfter)
            }
        } finally {
            state.value = Link.Offline
        }
    }

    /** Does nothing unless online. */
    fun send(symbol: Symbol, unitMs: UInt) {
        joined?.send(signalMessage(symbol, unitMs))
    }

    /** Runs one connection and returns why it ended. */
    private suspend fun session(url: String, join: String): String {
        val handshake = Handshake(serverKey)
        val incoming = Channel<ByteString>(Channel.UNLIMITED)
        var opened = false
        var ending = "The server closed the connection"
        val listener = object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                opened = true
                webSocket.send(handshake.hello().toByteString())
            }

            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                incoming.trySend(bytes)
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                incoming.close()
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                ending = t.message ?: t.javaClass.simpleName
                incoming.close()
            }
        }
        val socket = http.newWebSocket(Request.Builder().url(url).build(), listener)
        try {
            val reply = incoming.receiveCatching().getOrNull()
                ?: return if (opened) WRONG_KEY else ending
            val secure = try {
                SecureSocket(socket, handshake.finish(reply.toByteArray()))
            } catch (_: ProtocolException) {
                return WRONG_KEY
            }
            secure.send(join)
            for (sealed in incoming) {
                val message = try {
                    parseServerMessage(secure.open(sealed))
                } catch (_: ProtocolException) {
                    return "The server sent something this app doesn't understand"
                }
                when (message) {
                    is ServerMessage.Error -> return message.reason
                    is ServerMessage.Joined -> {
                        joined = secure
                        state.value = Link.Online
                    }
                    else -> {}
                }
                onMessage(message)
            }
            return ending
        } finally {
            joined = null
            socket.close(1000, null)
        }
    }

    private companion object {
        const val WRONG_KEY = "This server doesn't have the key this app was built for"
    }
}
