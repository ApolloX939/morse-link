package io.github.apollox939.morselink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ProgressStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun `progress is kept`() {
        val trainer = ProgressStore(folder.root).load()
        assertEquals("KM", trainer.known())
        trainer.setKnown(5u)
        ProgressStore(folder.root).save(trainer)
        assertEquals("KMURE", ProgressStore(folder.root).load().known())
    }

    @Test
    fun `a damaged file is set aside and not lost`() {
        folder.root.resolve("progress.json").writeText("junk")
        assertEquals("KM", ProgressStore(folder.root).load().known())
        val kept = folder.root.listFiles()!!.filter { it.readText() == "junk" }
        assertTrue(kept.single().name.startsWith("progress-damaged"))
    }
}
