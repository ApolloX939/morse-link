package io.github.apollox939.morselink

import io.github.apollox939.morselink.core.Mode
import io.github.apollox939.morselink.core.Trainer
import io.github.apollox939.morselink.core.spacing
import io.github.apollox939.morselink.core.symbolsOf
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class TrainingTest {
    private val trainer = Trainer(null)
    private val beeps = mutableListOf<Pair<Long, Long>>()
    private var sounding = false
    private var saves = 0

    private fun TestScope.training() = Training(
        scope = backgroundScope,
        trainer = trainer,
        spacing = { spacing(20u, 20u) },
        sendingUnitMs = { 100u },
        on = { ms ->
            beeps += testScheduler.currentTime to ms
            sounding = true
        },
        off = { sounding = false },
        onProgress = { saves++ },
        steadyMs = { testScheduler.currentTime },
        epochSeconds = { 1000 },
    )

    private fun TestScope.wait(ms: Long) {
        testScheduler.advanceTimeBy(ms)
        testScheduler.runCurrent()
    }

    /** Lets a drill play one character, and returns it. */
    private fun TestScope.nextDrill(training: Training): String {
        while (training.phase != Phase.ANSWERING) wait(10)
        return training.sent
    }

    @Test
    fun `learn plays for a minute, waits for typing, then grades`() = runTest {
        val training = training()
        training.start(Mode.LEARN)
        wait(30_000)
        assertEquals(Phase.PLAYING, training.phase)
        while (training.phase == Phase.PLAYING) wait(100)
        assertEquals(Phase.FINISHING, training.phase)
        assertTrue(currentTime in 60_000..75_000)
        assertTrue(training.sent.all { it in "KM " })

        training.type(training.sent.dropLast(2))
        wait(4_000)
        training.type(training.sent)
        wait(4_000)
        assertNull("typing restarts the wait", training.grade)
        wait(1_500)
        assertEquals(Phase.IDLE, training.phase)
        assertEquals(training.grade!!.sent, training.grade!!.correct)
        assertEquals(1, trainer.sessions().size)
        assertEquals(1, saves)
    }

    @Test
    fun `characters are played with the right timing`() = runTest {
        val training = training()
        training.start(Mode.LEARN)
        wait(20_000)
        val expected = training.sent.filter { it != ' ' }.take(3)
            .flatMap { symbolsOf(it.toString()) }
            .map { if (it.name == "DIT") 60L else 180L }
        assertEquals(expected, beeps.take(expected.size).map { it.second })
        val first = symbolsOf(training.sent).size
        val gap = beeps[first].first - beeps[first - 1].let { it.first + it.second }
        assertEquals(180L, gap)
    }

    @Test
    fun `passing a lesson offers the next character`() = runTest {
        val training = training()
        training.start(Mode.LEARN)
        wait(20_000)
        training.type(training.sent)
        training.finishNow()
        assertEquals("U", training.nextCharacter)
        training.learnNext()
        assertEquals("KMU", training.known)
        assertNull(training.nextCharacter)
    }

    @Test
    fun `failing a lesson does not`() = runTest {
        val training = training()
        training.start(Mode.LEARN)
        wait(20_000)
        training.finishNow()
        assertEquals(0u, training.grade!!.correct)
        assertNull(training.nextCharacter)
    }

    @Test
    fun `leaving stops the sound and records nothing`() = runTest {
        val training = training()
        training.start(Mode.LEARN)
        while (!sounding) wait(10)
        training.cancel()
        wait(0)
        assertFalse(sounding)
        assertEquals(Phase.IDLE, training.phase)
        val played = beeps.size
        wait(5_000)
        assertEquals(played, beeps.size)
        assertEquals(0, trainer.sessions().size)
    }

    @Test
    fun `copy explains when too few characters are known`() = runTest {
        val training = training()
        training.start(Mode.COPY)
        wait(100)
        assertEquals(Phase.IDLE, training.phase)
        assertNotNull(training.problem)
        training.jumpTo(20)
        training.start(Mode.COPY)
        wait(1_000)
        assertEquals(Phase.PLAYING, training.phase)
        assertNull(training.problem)
    }

    @Test
    fun `drill times right answers and moves on`() = runTest {
        val training = training()
        training.start(Mode.DRILL)
        val first = nextDrill(training)
        wait(400)
        training.type(first.lowercase())
        wait(0)
        assertEquals(Answer(first, first, 400), training.answer)
        val second = nextDrill(training)
        assertNotEquals(first, second)
        training.finishNow()
        val session = trainer.sessions().single()
        assertEquals(1u, session.sent)
        assertEquals(400u, session.reactionMs)
    }

    @Test
    fun `drill replays a missed character`() = runTest {
        val training = training()
        training.start(Mode.DRILL)
        val sent = nextDrill(training)
        val before = beeps.size
        val wrong = if (sent == "K") "M" else "K"
        training.type(wrong)
        wait(2_000)
        assertEquals(Answer(sent, wrong, null), training.answer)
        assertEquals(before + symbolsOf(sent).size, beeps.size)
        assertEquals(wrong, trainer.mixUps(1u).single().typed)
    }

    /** A text field reports only changes, so it must show what was typed. */
    @Test
    fun `drill shows the answer until the next character`() = runTest {
        val training = training()
        training.start(Mode.DRILL)
        wait(850)
        training.type("m")
        assertEquals("typed too early", "M", training.typed)
        nextDrill(training)
        training.type("Mk")
        wait(0)
        assertEquals("K", training.typed)
        assertEquals("K", training.answer!!.typed)
        nextDrill(training)
        assertEquals("", training.typed)
    }

    @Test
    fun `drill can play a character again without timing it`() = runTest {
        val training = training()
        training.start(Mode.DRILL)
        val sent = nextDrill(training)
        val before = beeps.size
        training.replay()
        wait(1_000)
        assertEquals(before + symbolsOf(sent).size, beeps.size)
        training.type(sent)
        wait(0)
        assertEquals(Answer(sent, sent, null), training.answer)
    }

    @Test
    fun `a drill without answers is not recorded`() = runTest {
        val training = training()
        training.start(Mode.DRILL)
        nextDrill(training)
        training.finishNow()
        assertEquals(0, trainer.sessions().size)
    }

    @Test
    fun `sending is graded after a pause`() = runTest {
        val training = training()
        training.start(Mode.SEND)
        val prompt = training.sent
        wait(10_000)
        assertNull("nothing keyed yet", training.report)

        for ((w, word) in prompt.split(" ").withIndex()) {
            if (w > 0) wait(400)
            for (c in word) {
                for (symbol in symbolsOf(c.toString())) {
                    val length = if (symbol.name == "DIT") 100L else 300L
                    training.keyDown()
                    wait(length)
                    training.keyed(currentTime - length, currentTime)
                    wait(100)
                }
                wait(200)
            }
        }
        assertNull(training.report)
        wait(3_000)
        val report = training.report!!
        assertEquals(prompt, report.text)
        assertEquals(100u, report.copied)
        assertEquals(100u, report.timing)
        assertEquals(1, trainer.sessions().size)
    }

    @Test
    fun `holding the key does not count as a pause`() = runTest {
        val training = training()
        training.start(Mode.SEND)
        training.keyDown()
        wait(100)
        training.keyed(0, 100)
        training.keyDown()
        wait(10_000)
        assertNull(training.report)
    }
}
