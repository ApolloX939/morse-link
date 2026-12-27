package io.github.apollox939.morselink

/** Who wants a light or sound on. */
enum class User { KEYING, RECEIVING }

/** Something that is on while anyone wants it on. Reports only changes. */
class SharedSwitch(private val onChange: (Boolean) -> Unit) {
    private val users = mutableSetOf<User>()

    fun set(user: User, on: Boolean) {
        val before = users.isNotEmpty()
        if (on) users += user else users -= user
        val after = users.isNotEmpty()
        if (before != after) onChange(after)
    }
}
