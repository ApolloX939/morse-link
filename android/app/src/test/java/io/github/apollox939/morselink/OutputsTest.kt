package io.github.apollox939.morselink

import io.github.apollox939.morselink.Output.FLASHLIGHT
import io.github.apollox939.morselink.Output.TONE
import io.github.apollox939.morselink.Output.VIBRATION
import org.junit.Assert.assertEquals
import org.junit.Test

class OutputsTest {
    @Test
    fun `outputs can be combined`() {
        assertEquals(setOf(TONE, VIBRATION), setOf(TONE).toggle(VIBRATION))
        assertEquals(setOf(FLASHLIGHT), setOf(TONE, FLASHLIGHT).toggle(TONE))
    }

    @Test
    fun `the last output cannot be turned off`() {
        assertEquals(setOf(VIBRATION), setOf(VIBRATION).toggle(VIBRATION))
    }
}
