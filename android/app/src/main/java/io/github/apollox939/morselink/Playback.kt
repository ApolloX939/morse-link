package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.Symbol
import io.github.apollox939.morselink.core.offMs
import io.github.apollox939.morselink.core.onMs
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay

/** Plays received symbols one after another, which also smooths out network delays. */
class Playback(private val on: (ms: Long) -> Unit, private val off: () -> Unit) {
    private val queue = Channel<Pair<Symbol, UInt>>(256, BufferOverflow.DROP_OLDEST)

    fun add(symbol: Symbol, unitMs: UInt) {
        queue.trySend(symbol to unitMs)
    }

    /** Plays until canceled. */
    suspend fun run() {
        for ((symbol, unitMs) in queue) {
            val lit = onMs(symbol, unitMs).toLong()
            if (lit > 0) {
                try {
                    on(lit)
                    delay(lit)
                } finally {
                    off()
                }
            }
            delay(offMs(symbol, unitMs).toLong())
        }
    }
}
