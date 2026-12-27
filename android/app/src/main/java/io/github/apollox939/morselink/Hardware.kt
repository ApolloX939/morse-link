package io.github.apollox939.morselink

import android.content.Context
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Process
import android.os.VibrationEffect
import android.os.Vibrator
import java.util.concurrent.Executors
import kotlin.concurrent.thread
import kotlin.math.PI
import kotlin.math.sin
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The flashlight. It is lit while anything wants it lit. */
class Torch(context: Context) {
    private val cameras = context.getSystemService(CameraManager::class.java)
    private val cameraId = findCameraWithFlash()
    private val switch = SharedSwitch { lit -> worker.execute { switchTo(lit) } }
    private val state = MutableStateFlow<String?>(null)

    // Switching the light can block, and must stay in order.
    private val worker = Executors.newSingleThreadExecutor()

    val isAvailable = cameraId != null

    /** Why the light last failed to switch, or null if it worked. */
    val problem: StateFlow<String?> = state.asStateFlow()

    /** Call from the main thread. */
    fun set(user: User, lit: Boolean) = switch.set(user, lit)

    /** Lets the last switch finish, then stops. */
    fun close() = worker.shutdown()

    private fun switchTo(lit: Boolean) {
        val id = cameraId ?: return
        state.value = try {
            cameras.setTorchMode(id, lit)
            null
        } catch (_: CameraAccessException) {
            "The flashlight is unavailable. Another app may be using the camera."
        }
    }

    private fun findCameraWithFlash(): String? = try {
        cameras.cameraIdList.firstOrNull {
            cameras.getCameraCharacteristics(it)[CameraCharacteristics.FLASH_INFO_AVAILABLE] == true
        }
    } catch (_: CameraAccessException) {
        null
    }
}

class Buzzer(context: Context) {
    private val vibrator = context.getSystemService(Vibrator::class.java)

    val isAvailable = vibrator.hasVibrator()

    fun buzz(ms: Long) {
        vibrator.vibrate(VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE))
    }
}

/**
 * A steady beep. Between `start` and `stop` it streams silence, so that each
 * beep begins right away.
 */
class Beeper {
    private class Session {
        @Volatile var running = true
    }

    @Volatile
    private var sounding = false
    private var session: Session? = null
    private val switch = SharedSwitch { sounding = it }

    fun start() {
        if (session != null) return
        val current = Session().also { session = it }
        thread(name = "beeper") { stream(current) }
    }

    fun stop() {
        session?.running = false
        session = null
    }

    fun set(user: User, on: Boolean) = switch.set(user, on)

    private fun stream(session: Session) {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
        val track = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setSampleRate(SAMPLE_RATE)
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                    .build(),
            )
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .build()
        try {
            // A short buffer keeps the beep in step with the finger. It grows if
            // this phone can't keep up.
            track.setBufferSizeInFrames(BLOCK * 4)
            var underruns = 0
            track.play()
            val block = ShortArray(BLOCK)
            var phase = 0.0
            var gain = 0.0
            while (session.running) {
                val target = if (sounding) 1.0 else 0.0
                for (i in block.indices) {
                    // Fade over one block, because a sudden start or stop clicks.
                    gain += (target - gain).coerceIn(-1.0 / BLOCK, 1.0 / BLOCK)
                    block[i] = (sin(phase) * gain * VOLUME * Short.MAX_VALUE).toInt().toShort()
                    phase = (phase + 2 * PI * FREQUENCY / SAMPLE_RATE) % (2 * PI)
                }
                if (track.write(block, 0, block.size) < 0) break
                if (track.underrunCount > underruns) {
                    underruns = track.underrunCount
                    track.setBufferSizeInFrames(track.bufferSizeInFrames + BLOCK * 2)
                }
            }
        } finally {
            track.release()
        }
    }

    private companion object {
        const val SAMPLE_RATE = 48_000
        const val FREQUENCY = 650.0
        const val VOLUME = 0.6

        /** 5 ms of sound. */
        const val BLOCK = 240
    }
}
