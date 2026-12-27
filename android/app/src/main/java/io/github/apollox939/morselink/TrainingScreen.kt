package io.github.apollox939.morselink

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SecondaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import io.github.apollox939.morselink.core.Grade
import io.github.apollox939.morselink.core.Mode
import io.github.apollox939.morselink.core.SendReport
import io.github.apollox939.morselink.core.kochOrder
import java.util.Locale

private enum class Page(val label: String, val mode: Mode?) {
    LEARN("Learn", Mode.LEARN),
    DRILL("Drill", Mode.DRILL),
    SEND("Send", Mode.SEND),
    COPY("Copy", Mode.COPY),
    STATS("Stats", null),
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TrainingScreen(model: MorseViewModel, modifier: Modifier) {
    val training = model.training
    var page by rememberSaveable { mutableStateOf(Page.LEARN) }
    SecondaryTabRow(page.ordinal) {
        for (each in Page.entries) {
            Tab(
                page == each,
                {
                    training.cancel()
                    training.clear()
                    page = each
                },
                text = { Text(each.label, maxLines = 1, softWrap = false) },
            )
        }
    }
    Column(
        modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        when (page) {
            Page.LEARN -> LearnPage(model)
            Page.DRILL -> DrillPage(model)
            Page.SEND -> SendPage(training)
            Page.COPY -> CopyPage(model)
            Page.STATS -> StatsPage(training.stats, training.known)
        }
    }
    if (page == Page.SEND) {
        KeyerOptions(model)
        if (!WindowInsets.isImeVisible) Keys(model)
    }
}

@Composable
private fun LearnPage(model: MorseViewModel) {
    val training = model.training
    if (training.phase == Phase.IDLE) {
        Lesson(training)
        training.grade?.let { grade ->
            GradeView(grade, "groups")
            val next = training.nextCharacter
            when {
                next != null -> Button(training::learnNext) { Text("Passed! Add $next") }
                grade.passed -> Text("Passed, and you know every character. Try Copy, or a faster speed.")
                else -> Text("90% passes the lesson. The ones you missed will come up more often.")
            }
        }
        Button({ training.start(Mode.LEARN) }) { Text("Start") }
        PlayOptions(model)
    } else {
        TypeAlong(training)
    }
}

@Composable
private fun Lesson(training: Training) {
    val known = training.known
    val total = kochOrder().length
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                "Lesson ${known.length - 1} of ${total - 1}",
                style = MaterialTheme.typography.titleMedium,
            )
            Text(known.toList().joinToString(" "), fontFamily = FontFamily.Monospace)
        }
        OutlinedButton({ training.jumpTo(known.length - 1) }, enabled = known.length > 2) {
            Text("Back")
        }
        OutlinedButton({ training.jumpTo(known.length + 1) }, enabled = known.length < total) {
            Text("Skip")
        }
    }
}

@Composable
private fun CopyPage(model: MorseViewModel) {
    val training = model.training
    if (training.phase == Phase.IDLE) {
        Text("A minute of words, radio terms and callsigns, using the characters you know.")
        training.problem?.let { Text(it, color = MaterialTheme.colorScheme.primary) }
        training.grade?.let { GradeView(it, "words") }
        Button({ training.start(Mode.COPY) }) { Text("Start") }
        PlayOptions(model)
    } else {
        TypeAlong(training)
    }
}

@Composable
private fun DrillPage(model: MorseViewModel) {
    val training = model.training
    val score = "${training.right} of ${training.answered} right"
    if (training.phase == Phase.IDLE) {
        Text("One character at a time. Type it as soon as you recognize it.")
        if (training.answered > 0) Text(score, style = MaterialTheme.typography.titleMedium)
        Button({ training.start(Mode.DRILL) }) { Text("Start") }
        PlayOptions(model)
        return
    }
    val answer = training.answer
    val waiting = training.phase == Phase.ANSWERING
    Text(
        when {
            waiting -> "What was that?"
            answer == null -> "Listen…"
            answer.isRight -> "${answer.sent} is right" +
                answer.reactionMs?.let { String.format(Locale.US, ", in %.1f s", it / 1000.0) }.orEmpty()
            answer.typed == null -> "That was ${answer.sent}"
            else -> "That was ${answer.sent}, not ${answer.typed}"
        },
        style = MaterialTheme.typography.headlineSmall,
    )
    Text(score)
    TypingField(training.typed, "Your answer", training::type, onDone = {})
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(training::replay, enabled = waiting) { Text("Replay") }
        OutlinedButton(training::giveUp, enabled = waiting) { Text("Show me") }
        Button(training::finishNow) { Text("Stop") }
    }
}

@Composable
private fun SendPage(training: Training) {
    val isSending = training.phase == Phase.SENDING
    if (training.sent.isEmpty()) {
        Text("Key the text you're given with the buttons below. Pause for 3 seconds to have it graded.")
    } else {
        Text("Key this", style = MaterialTheme.typography.labelMedium)
        Text(
            training.sent,
            fontFamily = FontFamily.Monospace,
            style = MaterialTheme.typography.headlineMedium,
        )
    }
    Button({ training.start(Mode.SEND) }) {
        Text(if (isSending) "Different text" else if (training.sent.isEmpty()) "Start" else "Next")
    }
    training.report?.let { ReportView(it) }
}

@Composable
private fun ReportView(report: SendReport) {
    val number = { value: Double? -> value?.let { String.format(Locale.US, "%.1f", it) } ?: "–" }
    Text("A receiver would hear", style = MaterialTheme.typography.labelMedium)
    Text(report.text.ifEmpty { "nothing" }, fontFamily = FontFamily.Monospace)
    Text(
        "${report.copied}% copied · ${report.timing}% timing · ${number(report.wpm)} WPM",
        style = MaterialTheme.typography.titleMedium,
    )
    Text(
        "In dits: dah ${number(report.dah)} (3), inside letters ${number(report.innerGap)} (1), " +
            "between letters ${number(report.letterGap)} (3), between words ${number(report.wordGap)} (7)",
        style = MaterialTheme.typography.bodySmall,
    )
    for (tip in report.tips.take(3)) Text("• $tip")
}

/** What to do while code plays: type, or stop early. */
@Composable
private fun TypeAlong(training: Training) {
    val isPlaying = training.phase == Phase.PLAYING
    Text(
        if (isPlaying) "Type what you hear. Skip anything you miss." else "That's all. Finish typing.",
    )
    TypingField(training.typed, "What you hear", training::type, training::finishNow)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(training::finishNow) { Text("Grade now") }
        OutlinedButton({
            training.cancel()
            training.clear()
        }) { Text("Cancel") }
    }
}

@Composable
private fun TypingField(text: String, label: String, onType: (String) -> Unit, onDone: () -> Unit) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    OutlinedTextField(
        text,
        onType,
        Modifier.fillMaxWidth().focusRequester(focus),
        label = { Text(label) },
        textStyle = MaterialTheme.typography.titleLarge.copy(fontFamily = FontFamily.Monospace),
        // Keyboards don't suggest words for this type, which would change what is typed.
        keyboardOptions = KeyboardOptions(
            autoCorrectEnabled = false,
            keyboardType = KeyboardType.Uri,
            imeAction = ImeAction.Done,
        ),
        keyboardActions = KeyboardActions(onDone = { onDone() }),
    )
}

@Composable
private fun PlayOptions(model: MorseViewModel) {
    val settings = model.settings
    OutputOptions(model, "Play code as")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SpeedField("Letters", settings.characterWpm, model.speeds, Modifier.weight(1f)) {
            model.update { copy(characterWpm = it) }
        }
        SpeedField("Overall", settings.overallWpm, model.speeds, Modifier.weight(1f)) {
            model.update { copy(overallWpm = it) }
        }
    }
    Text(
        "Speeds are in words per minute. A lower overall speed adds time to think between letters.",
        style = MaterialTheme.typography.bodySmall,
    )
}

@Composable
private fun GradeView(grade: Grade, unit: String) {
    val percent = if (grade.sent == 0u) 0 else (100 * grade.correct.toInt() / grade.sent.toInt())
    Text("$percent% correct", style = MaterialTheme.typography.headlineMedium)
    Text(
        "${grade.correct} of ${grade.sent} characters · ${grade.extra} extra · " +
            "${grade.perfectWords} of ${grade.words} $unit perfect",
        style = MaterialTheme.typography.bodySmall,
    )
    val missed = SpanStyle(MaterialTheme.colorScheme.error, textDecoration = TextDecoration.Underline)
    Text(
        buildAnnotatedString {
            var word = 0u
            for (mark in grade.marks) {
                if (mark.word != word) append("  ")
                word = mark.word
                val sent = mark.sent
                when {
                    sent == null -> withStyle(missed) { append("+${mark.typed}") }
                    sent == mark.typed -> append(sent)
                    else -> withStyle(missed) { append("$sent(${mark.typed ?: "–"})") }
                }
            }
        },
        fontFamily = FontFamily.Monospace,
    )
    Text(
        "Underlined: what was sent, then what you typed. + marks extra characters.",
        style = MaterialTheme.typography.bodySmall,
    )
}
