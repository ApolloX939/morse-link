package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.ProtocolException
import io.github.apollox939.morselink.core.Trainer
import java.io.File

/** Keeps training progress in a file. */
class ProgressStore(private val folder: File) {
    private val file = folder.resolve("progress.json")

    fun load(): Trainer {
        if (!file.exists()) return Trainer(null)
        return try {
            Trainer(file.readText())
        } catch (_: ProtocolException) {
            // Set it aside, so that the next save doesn't destroy it.
            file.renameTo(folder.resolve("progress-damaged-${System.currentTimeMillis()}.json"))
            Trainer(null)
        }
    }

    /** Replaces the file in one step, so a crash can't leave half of it. */
    fun save(trainer: Trainer) {
        val fresh = folder.resolve("progress.json.new")
        fresh.writeText(trainer.save())
        fresh.renameTo(file)
    }
}
