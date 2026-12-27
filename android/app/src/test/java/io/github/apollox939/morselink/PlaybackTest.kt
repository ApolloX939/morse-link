package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.Symbol
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PlaybackTest {
    @Test
    fun `plays symbols with standard timing even when they arrive at once`() = runTest {
        val events = mutableListOf<Pair<Long, String>>()
        val playback = Playback(
            on = { ms -> events += currentTime to "on $ms" },
            off = { events += currentTime to "off" },
        )
        val player = launch { playback.run() }
        for (symbol in listOf(Symbol.DIT, Symbol.DAH, Symbol.LETTER_GAP, Symbol.DIT)) {
            playback.add(symbol, 100u)
        }
        testScheduler.advanceTimeBy(5000)
        player.cancel()

        assertEquals(
            listOf(
                0L to "on 100", 100L to "off",
                200L to "on 300", 500L to "off",
                800L to "on 100", 900L to "off",
            ),
            events,
        )
    }

    @Test
    fun `stopping in the middle of a symbol turns the output off`() = runTest {
        var lit = false
        val playback = Playback(on = { lit = true }, off = { lit = false })
        val player = launch { playback.run() }
        playback.add(Symbol.DAH, 100u)
        testScheduler.advanceTimeBy(50)
        assertEquals(true, lit)
        player.cancel()
        testScheduler.runCurrent()
        assertEquals(false, lit)
    }
}
