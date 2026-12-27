package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.Decoded
import io.github.apollox939.morselink.core.Decoder
import io.github.apollox939.morselink.core.Symbol
import org.junit.Assert.assertEquals
import org.junit.Test

class LinesTest {
    private val lines = mutableListOf<Line>()

    private fun text(from: String?, text: String) = lines.show(from, Decoded.Text(text))

    @Test
    fun `text of one sender stays together`() {
        text(null, " ")
        text(null, "A")
        text(null, "B ")
        text("X", "C")
        assertEquals(listOf(Line(null, "AB "), Line("X", "C")), lines)
    }

    @Test
    fun `erasing takes only the last word of the sender`() {
        text(null, "CQ ")
        text(null, "DX ")
        text("X", "HI")
        lines.show(null, Decoded.EraseWord)
        assertEquals(listOf(Line(null, "CQ "), Line("X", "HI")), lines)
        lines.show(null, Decoded.EraseWord)
        lines.show(null, Decoded.EraseWord)
        assertEquals(listOf(Line("X", "HI")), lines)
    }

    @Test
    fun `eight dits are the signal to erase`() {
        val decoder = Decoder()
        repeat(8) { assertEquals(null, decoder.push(Symbol.DIT)) }
        assertEquals(Decoded.EraseWord, decoder.push(Symbol.LETTER_GAP))
    }
}
