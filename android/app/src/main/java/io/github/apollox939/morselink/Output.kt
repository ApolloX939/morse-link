package io.github.apollox939.morselink

/** Ways to play Morse received from other phones. */
enum class Output(val label: String) {
    TONE("Tone"),
    VIBRATION("Vibration"),
    FLASHLIGHT("Flashlight"),
}

/** Adds or removes an output, always leaving at least one. */
fun Set<Output>.toggle(output: Output): Set<Output> =
    if (output in this) (this - output).ifEmpty { this } else this + output
