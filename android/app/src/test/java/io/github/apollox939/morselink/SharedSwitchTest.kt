package io.github.apollox939.morselink

import io.github.apollox939.morselink.User.KEYING
import io.github.apollox939.morselink.User.RECEIVING
import org.junit.Assert.assertEquals
import org.junit.Test

class SharedSwitchTest {
    private val changes = mutableListOf<Boolean>()
    private val switch = SharedSwitch { changes += it }

    @Test
    fun `stays on until everyone is done`() {
        switch.set(KEYING, true)
        switch.set(RECEIVING, true)
        switch.set(KEYING, false)
        assertEquals(listOf(true), changes)
        switch.set(RECEIVING, false)
        assertEquals(listOf(true, false), changes)
    }

    @Test
    fun `repeated requests change nothing`() {
        switch.set(KEYING, false)
        switch.set(KEYING, true)
        switch.set(KEYING, true)
        assertEquals(listOf(true), changes)
    }
}
