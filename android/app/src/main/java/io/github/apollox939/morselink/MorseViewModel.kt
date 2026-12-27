package io.github.apollox939.morselink

import android.app.Application
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.apollox939.morselink.core.Decoder
import io.github.apollox939.morselink.core.Keyer
import io.github.apollox939.morselink.core.ProtocolException
import io.github.apollox939.morselink.core.ServerMessage
import io.github.apollox939.morselink.core.Symbol
import io.github.apollox939.morselink.core.builtInServerKey
import io.github.apollox939.morselink.core.maxWpm
import io.github.apollox939.morselink.core.minWpm
import io.github.apollox939.morselink.core.onMs
import io.github.apollox939.morselink.core.spacing
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Decoded text from one sender. `from` is null for this phone. */
data class Line(val from: String?, val text: String)

/** Everything here runs on the main thread. */
class MorseViewModel(application: Application) : AndroidViewModel(application) {
    private val store = SettingsStore(application)
    private val beeper = Beeper()
    private val buzzer = Buzzer(application)
    private val torch = Torch(application)

    var settings by mutableStateOf(store.load())
        private set
    var lightOn by mutableStateOf(false)
        private set
    var networkOn by mutableStateOf(false)
        private set

    /** Why the network could not be turned on. */
    var problem by mutableStateOf<String?>(null)
        private set
    val lines = mutableStateListOf<Line>()
    val peers = mutableStateListOf<String>()

    val speeds = minWpm().toInt()..maxWpm().toInt()
    val hasTorch = torch.isAvailable
    val torchProblem = torch.problem
    val availableOutputs = buildSet {
        add(Output.TONE)
        if (buzzer.isAvailable) add(Output.VIBRATION)
        if (hasTorch) add(Output.FLASHLIGHT)
    }

    private val keyer = Keyer(settings.wpm.toUInt())
    private val myDecoder = Decoder()
    private val peerDecoders = mutableMapOf<String, Decoder>()
    private val client = RelayClient(builtInServerKey(), onMessage = ::receive)
    private var playback: Playback? = null
    private var keying: Job? = null
    private var network: Job? = null
    private var visible = false

    val link = client.link

    /** Whether the training screen is open. Nothing keyed there is sent. */
    var isTraining by mutableStateOf(false)
        private set
    private val progress = ProgressStore(application.filesDir)
    private val trainer = progress.load()
    val training = Training(
        scope = viewModelScope,
        trainer = trainer,
        spacing = { spacing(settings.characterWpm.toUInt(), settings.overallWpm.toUInt()) },
        sendingUnitMs = keyer::unitMs,
        on = ::startOutputs,
        off = ::stopOutputs,
        onProgress = { progress.save(trainer) },
        steadyMs = SystemClock::uptimeMillis,
        epochSeconds = { System.currentTimeMillis() / 1000 },
    )
    private var pressedAt = 0L

    fun openTraining(open: Boolean) {
        isTraining = open
        keyer.reset()
        stopKeyOutputs()
        training.cancel()
        training.clear()
    }

    fun update(change: Settings.() -> Settings) {
        val old = settings
        settings = old.change()
        store.save(settings)
        if (settings.wpm != old.wpm) keyer.setWpm(settings.wpm.toUInt())
        if (settings.twoButtons != old.twoButtons) {
            keyer.reset()
            stopKeyOutputs()
        }
    }

    fun turnLight(on: Boolean) {
        lightOn = on
        if (!on) torch.set(User.KEYING, false)
    }

    fun turnNetwork(on: Boolean) {
        problem = null
        network?.cancel()
        networkOn = false
        if (!on) return

        val url = serverUrl(settings.server)
        if (url == null) {
            problem = "Enter a server, such as 192.168.1.5 or wss://example.com"
            return
        }
        networkOn = true
        network = viewModelScope.launch {
            try {
                stayConnected(url)
            } catch (e: ProtocolException.Invalid) {
                problem = e.reason
                networkOn = false
            }
        }
    }

    /** Starts watching the keyer. Call when the app becomes visible. */
    fun startKeying() {
        keying?.cancel()
        visible = true
        updateBeeper()
        keying = viewModelScope.launch {
            while (true) {
                keyer.poll(SystemClock.uptimeMillis().toULong())?.let {
                    keyed(it)
                    sound(it)
                }
                delay(KEYER_POLL_MS)
            }
        }
    }

    fun stopKeying() {
        keying?.cancel()
        training.cancel()
        keyer.reset()
        stopKeyOutputs()
        visible = false
        updateBeeper()
    }

    fun press(time: Long) {
        keyer.press(time.toULong())
        pressedAt = time
        if (isTraining) training.keyDown()
        startKeyOutputs()
    }

    fun release(time: Long) {
        stopKeyOutputs()
        keyer.release(time.toULong())?.let(::keyed)
        if (isTraining) training.keyed(pressedAt, time)
    }

    fun tapDit() = keyer.tapDit()

    fun tapDah() = keyer.tapDah()

    override fun onCleared() {
        stopKeying()
        torch.set(User.RECEIVING, false)
        torch.close()
        beeper.stop()
    }

    private fun keyed(symbol: Symbol) {
        if (isTraining) return
        client.send(symbol, keyer.unitMs())
        myDecoder.push(symbol)?.let { append(null, it) }
    }

    private fun CoroutineScope.sound(symbol: Symbol) {
        val lit = onMs(symbol, keyer.unitMs()).toLong()
        if (lit == 0L) return
        if (isTraining) SystemClock.uptimeMillis().let { training.keyed(it, it + lit) }
        launch {
            startKeyOutputs()
            delay(lit)
            stopKeyOutputs()
        }
    }

    private suspend fun stayConnected(url: String) = coroutineScope {
        val player = Playback(on = ::startOutputs, off = ::stopOutputs)
        val playing = launch { player.run() }
        playback = player
        updateBeeper()
        try {
            client.run(url, settings.callsign, settings.channel)
        } finally {
            playing.cancel()
            // A newer connection may already have taken over.
            if (playback === player) {
                playback = null
                updateBeeper()
                peers.clear()
            }
        }
    }

    /** The beeper needs to stream only while something could make a sound. */
    private fun updateBeeper() {
        if (visible || playback != null) beeper.start() else beeper.stop()
    }

    private fun startKeyOutputs() {
        beeper.set(User.KEYING, true)
        if (lightOn) torch.set(User.KEYING, true)
    }

    private fun stopKeyOutputs() {
        beeper.set(User.KEYING, false)
        torch.set(User.KEYING, false)
    }

    private fun startOutputs(ms: Long) {
        val outputs = settings.outputs
        if (Output.TONE in outputs) beeper.set(User.RECEIVING, true)
        if (Output.VIBRATION in outputs) buzzer.buzz(ms)
        if (Output.FLASHLIGHT in outputs) torch.set(User.RECEIVING, true)
    }

    private fun stopOutputs() {
        beeper.set(User.RECEIVING, false)
        torch.set(User.RECEIVING, false)
    }

    private fun receive(message: ServerMessage) {
        when (message) {
            is ServerMessage.Joined -> {
                peers.clear()
                peers += message.peers
                peerDecoders.clear()
            }
            is ServerMessage.PeerJoined -> peers += message.callsign
            is ServerMessage.PeerLeft -> {
                peers -= message.callsign
                peerDecoders -= message.callsign
            }
            is ServerMessage.Signal -> {
                // Playing it now would get mixed up with the training.
                if (!isTraining) playback?.add(message.symbol, message.unitMs)
                peerDecoders.getOrPut(message.from) { Decoder() }.push(message.symbol)
                    ?.let { append(message.from, it) }
            }
            is ServerMessage.Error -> {}
        }
    }

    private fun append(from: String?, text: String) {
        val last = lines.lastOrNull()
        when {
            last != null && last.from == from -> lines[lines.lastIndex] = last.copy(text = last.text + text)
            text.isNotBlank() -> lines += Line(from, text)
        }
        if (lines.size > MAX_LINES) lines.removeAt(0)
    }

    private companion object {
        const val KEYER_POLL_MS = 5L
        const val MAX_LINES = 200
    }
}
