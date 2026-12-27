package io.github.apollox939.morselink

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.apollox939.morselink.core.CharacterReport
import io.github.apollox939.morselink.core.Grade
import io.github.apollox939.morselink.core.MixUp
import io.github.apollox939.morselink.core.Mode
import io.github.apollox939.morselink.core.Press
import io.github.apollox939.morselink.core.SendReport
import io.github.apollox939.morselink.core.Session
import io.github.apollox939.morselink.core.Spacing
import io.github.apollox939.morselink.core.Trainer
import io.github.apollox939.morselink.core.kochOrder
import io.github.apollox939.morselink.core.onMs
import io.github.apollox939.morselink.core.symbolsOf
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

enum class Phase {
    IDLE,

    /** Code is being played. */
    PLAYING,

    /** All code has been played, and the learner may still be typing. */
    FINISHING,

    /** A drill is waiting for an answer. */
    ANSWERING,

    /** The learner is keying. */
    SENDING,
}

/** An answer in a drill. `reactionMs` is known only for right answers at the first try. */
data class Answer(val sent: String, val typed: String?, val reactionMs: Long?) {
    val isRight get() = sent == typed
}

data class Stats(
    val sessions: List<Session>,
    val characters: List<CharacterReport>,
    val mixUps: List<MixUp>,
)

/** Runs practice sessions. Use it from one thread. */
class Training(
    private val scope: CoroutineScope,
    private val trainer: Trainer,
    private val spacing: () -> Spacing,
    private val sendingUnitMs: () -> UInt,
    private val on: (ms: Long) -> Unit,
    private val off: () -> Unit,
    private val onProgress: () -> Unit,
    private val steadyMs: () -> Long,
    private val epochSeconds: () -> Long,
) {
    var mode by mutableStateOf(Mode.LEARN)
        private set
    var phase by mutableStateOf(Phase.IDLE)
        private set

    /** What has been played, or what to key when sending. */
    var sent by mutableStateOf("")
        private set
    var typed by mutableStateOf("")
        private set
    var grade by mutableStateOf<Grade?>(null)
        private set
    var report by mutableStateOf<SendReport?>(null)
        private set

    /** The latest answer in a drill, and the totals so far. */
    var answer by mutableStateOf<Answer?>(null)
        private set
    var answered by mutableStateOf(0)
        private set
    var right by mutableStateOf(0)
        private set
    var problem by mutableStateOf<String?>(null)
        private set

    var known by mutableStateOf(trainer.known())
        private set

    /** The character to learn next, once the lesson is passed. */
    var nextCharacter by mutableStateOf<String?>(null)
        private set
    var stats by mutableStateOf(readStats())
        private set

    private var job: Job? = null
    private var startedAt = 0L
    private var playedUntil = 0L
    private val reactions = mutableListOf<Long>()
    private val answers = Channel<String>(Channel.CONFLATED)
    private val presses = mutableListOf<Press>()

    fun start(mode: Mode) {
        cancel()
        clear()
        this.mode = mode
        when (mode) {
            Mode.LEARN -> play { trainer.nextGroup() }
            Mode.COPY -> play { trainer.nextWord() }
            Mode.DRILL -> drill()
            Mode.SEND -> {
                sent = trainer.nextPrompt()
                phase = Phase.SENDING
            }
        }
    }

    /** Stops without grading. Answers already given in a drill still count. */
    fun cancel() {
        if (phase != Phase.IDLE && mode == Mode.DRILL) finishNow()
        job?.cancel()
        phase = Phase.IDLE
    }

    /** Forgets the last result, such as when switching modes. */
    fun clear() {
        sent = ""
        typed = ""
        grade = null
        report = null
        answer = null
        answered = 0
        right = 0
        problem = null
        nextCharacter = null
        reactions.clear()
        presses.clear()
    }

    /** Takes everything typed so far, or a single answer in a drill. */
    fun type(text: String) {
        val clean = text.uppercase().filter { it == ' ' || it in kochOrder() }
        if (mode == Mode.DRILL) {
            typed = clean.trim().takeLast(1)
            if (phase == Phase.ANSWERING && typed.isNotEmpty()) answers.trySend(typed)
        } else {
            typed = clean
            if (phase == Phase.FINISHING) finishAfter(TYPING_PAUSE_MS)
        }
    }

    /** Plays the current character of a drill again. */
    fun replay() {
        if (phase == Phase.ANSWERING) answers.trySend(REPLAY)
    }

    fun giveUp() {
        if (phase == Phase.ANSWERING) answers.trySend(GIVE_UP)
    }

    fun keyDown() {
        if (phase == Phase.SENDING) job?.cancel()
    }

    /** Takes one finished press of the key. */
    fun keyed(downMs: Long, upMs: Long) {
        if (phase != Phase.SENDING) return
        presses += Press(downMs.toULong(), upMs.toULong())
        finishAfter(KEYING_PAUSE_MS)
    }

    /** Ends the session and grades it. */
    fun finishNow() {
        if (phase == Phase.IDLE) return
        job?.cancel()
        phase = Phase.IDLE
        val now = epochSeconds().toULong()
        when (mode) {
            Mode.LEARN, Mode.COPY -> {
                if (sent.isBlank()) return
                val seconds = (playedUntil - startedAt) / 1000.0
                val result = trainer.finishCopying(mode, sent, typed, seconds, now)
                grade = result
                if (mode == Mode.LEARN && result.passed) {
                    nextCharacter = kochOrder().getOrNull(known.length)?.toString()
                }
            }
            Mode.DRILL -> {
                if (answered == 0) return
                val average = reactions.average().takeUnless { it.isNaN() }?.toInt()?.toUInt()
                trainer.finishDrill(answered.toUInt(), right.toUInt(), average, now)
            }
            Mode.SEND -> {
                if (presses.isEmpty()) return
                report = trainer.finishSending(presses.toList(), sendingUnitMs(), sent, now)
            }
        }
        progressed()
    }

    fun learnNext() = jumpTo(known.length + 1)

    /** Sets how many characters are known. */
    fun jumpTo(count: Int) {
        trainer.setKnown(count.coerceAtLeast(0).toUInt())
        known = trainer.known()
        nextCharacter = null
        progressed()
    }

    private fun play(next: () -> String?) {
        var word = next()
        if (word == null) {
            problem = "Copy needs more characters to spell words. Learn a few more first."
            return
        }
        phase = Phase.PLAYING
        job = scope.launch {
            delay(LEAD_IN_MS)
            startedAt = steadyMs()
            val pace = spacing()
            while (word != null && steadyMs() - startedAt < SESSION_MS) {
                for ((i, character) in word.orEmpty().withIndex()) {
                    if (i > 0) delay(pace.letterGapMs.toLong())
                    play(character.toString(), pace)
                    playedUntil = steadyMs()
                    sent += character
                }
                delay(pace.wordGapMs.toLong())
                sent += ' '
                word = next()
            }
            phase = Phase.FINISHING
            finishAfter(TYPING_PAUSE_MS)
        }
    }

    private fun drill() {
        phase = Phase.PLAYING
        job = scope.launch {
            delay(LEAD_IN_MS)
            var previous: String? = null
            while (true) {
                val character = trainer.nextCharacter(previous)
                previous = character
                ask(character)
            }
        }
    }

    private suspend fun ask(character: String) {
        phase = Phase.PLAYING
        typed = ""
        sent = character
        play(character, spacing())
        var heardAt: Long? = steadyMs()
        while (answers.tryReceive().isSuccess) { /* Drop late answers to the last one. */ }
        phase = Phase.ANSWERING
        var reply = answers.receive()
        while (reply == REPLAY) {
            play(character, spacing())
            heardAt = null
            reply = answers.receive()
        }

        val typed = reply.takeUnless { it == GIVE_UP }
        val isRight = typed == character
        val reaction = heardAt?.takeIf { isRight }?.let { steadyMs() - it }
        trainer.recordAnswer(character, typed, reaction?.toUInt())
        answer = Answer(character, typed, reaction)
        answered++
        if (isRight) right++
        reaction?.let { reactions += it }

        phase = Phase.PLAYING
        delay(AFTER_ANSWER_MS)
        if (!isRight) {
            play(character, spacing())
            delay(AFTER_MISS_MS)
        }
    }

    /** Plays one character, without the gap after it. */
    private suspend fun play(character: String, pace: Spacing) {
        for ((i, symbol) in symbolsOf(character).withIndex()) {
            if (i > 0) delay(pace.unitMs.toLong())
            val ms = onMs(symbol, pace.unitMs).toLong()
            try {
                on(ms)
                delay(ms)
            } finally {
                off()
            }
        }
    }

    private fun finishAfter(ms: Long) {
        val previous = job
        job = scope.launch {
            delay(ms)
            finishNow()
        }
        previous?.cancel()
    }

    private fun progressed() {
        stats = readStats()
        onProgress()
    }

    private fun readStats() = Stats(trainer.sessions(), trainer.characters(), trainer.mixUps(8u))

    private companion object {
        const val SESSION_MS = 60_000L
        const val LEAD_IN_MS = 800L
        const val TYPING_PAUSE_MS = 5_000L
        const val KEYING_PAUSE_MS = 3_000L
        const val AFTER_ANSWER_MS = 500L
        const val AFTER_MISS_MS = 1_500L
        const val REPLAY = "replay"
        const val GIVE_UP = "give up"
    }
}
