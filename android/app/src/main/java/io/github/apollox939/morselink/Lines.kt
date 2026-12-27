package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.Decoded
import io.github.apollox939.morselink.core.eraseWord

private const val MAX_LINES = 200

/** Decoded text from one sender. `from` is null for this phone. */
data class Line(val from: String?, val text: String)

/** Adds or erases text of one sender. */
fun MutableList<Line>.show(from: String?, decoded: Decoded) {
    when (decoded) {
        is Decoded.Text -> append(from, decoded.text)
        is Decoded.EraseWord -> {
            // Others may have sent something since.
            val index = indexOfLast { it.from == from }
            if (index < 0) return
            val kept = eraseWord(this[index].text)
            if (kept.isEmpty()) removeAt(index) else this[index] = this[index].copy(text = kept)
        }
    }
}

private fun MutableList<Line>.append(from: String?, text: String) {
    val last = lastOrNull()
    when {
        last != null && last.from == from -> this[lastIndex] = last.copy(text = last.text + text)
        text.isNotBlank() -> add(Line(from, text))
    }
    if (size > MAX_LINES) removeAt(0)
}
