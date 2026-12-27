package io.github.apollox939.morselink

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit

data class Settings(
    val server: String = "",
    val callsign: String = "",
    val channel: String = "",
    val wpm: Int = 12,
    val twoButtons: Boolean = false,
    val outputs: Set<Output> = setOf(Output.TONE),
)

class SettingsStore(context: Context) {
    private val preferences: SharedPreferences =
        context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    fun load(): Settings {
        val defaults = Settings()
        val saved = preferences.getStringSet("outputs", null).orEmpty()
        return Settings(
            server = preferences.getString("server", null) ?: defaults.server,
            callsign = preferences.getString("callsign", null) ?: defaults.callsign,
            channel = preferences.getString("channel", null) ?: defaults.channel,
            wpm = preferences.getInt("wpm", defaults.wpm),
            twoButtons = preferences.getBoolean("twoButtons", defaults.twoButtons),
            outputs = Output.entries.filter { it.name in saved }.toSet().ifEmpty { defaults.outputs },
        )
    }

    fun save(settings: Settings) = preferences.edit {
        putString("server", settings.server)
        putString("callsign", settings.callsign)
        putString("channel", settings.channel)
        putInt("wpm", settings.wpm)
        putBoolean("twoButtons", settings.twoButtons)
        putStringSet("outputs", settings.outputs.map { it.name }.toSet())
    }
}
