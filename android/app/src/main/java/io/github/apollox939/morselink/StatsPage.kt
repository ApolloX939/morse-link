package io.github.apollox939.morselink

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import io.github.apollox939.morselink.core.CharacterReport
import io.github.apollox939.morselink.core.Mode
import io.github.apollox939.morselink.core.Session
import java.text.DateFormat
import java.util.Date
import kotlin.math.roundToInt

/** A darker step of the app's amber, which reads better as a thin line. */
private val ChartLine = Color(0xFFC98A1B)

@Composable
fun StatsPage(stats: Stats, known: String) {
    val sessions = stats.sessions
    if (sessions.isEmpty()) {
        Text("Your progress will appear here after your first practice session.")
        return
    }
    val sent = stats.characters.sumOf { it.sent.toInt() }
    val correct = stats.characters.sumOf { it.correct.toInt() }
    Row(horizontalArrangement = Arrangement.spacedBy(24.dp)) {
        Tile("${known.length}", "characters learned")
        Tile("${sessions.size}", "sessions")
        if (sent > 0) Tile("${100 * correct / sent}%", "right overall")
    }

    if (stats.characters.isNotEmpty()) Characters(stats.characters)

    val percent = { value: Double -> "${value.roundToInt()}%" }
    fun of(mode: Mode) = sessions.filter { it.mode == mode }
    LineChart("Learn: characters right", of(Mode.LEARN), { it.score.toDouble() }, 100.0, percent)
    LineChart("Copy: characters right", of(Mode.COPY), { it.score.toDouble() }, 100.0, percent)
    LineChart("Copy: speed", of(Mode.COPY), Session::wpm, null) { "${it.roundToInt()} WPM" }
    LineChart(
        "Drill: reaction time (lower is better)",
        of(Mode.DRILL).filter { it.reactionMs != null },
        { it.reactionMs!!.toDouble() / 1000 },
        null,
    ) { "${(it * 10).roundToInt() / 10.0} s" }
    LineChart("Send: timing", of(Mode.SEND), { it.score.toDouble() }, 100.0, percent)

    if (stats.mixUps.isNotEmpty()) {
        Heading("Characters you mix up")
        for (mixUp in stats.mixUps) {
            Text("${mixUp.sent} heard as ${mixUp.typed}, ${times(mixUp.times.toInt())}")
        }
    }
    History(sessions)
}

private fun times(count: Int) = if (count == 1) "once" else "$count times"

@Composable
private fun Heading(text: String) = Text(text, style = MaterialTheme.typography.titleMedium)

@Composable
private fun Tile(value: String, label: String) = Column {
    Text(value, style = MaterialTheme.typography.headlineMedium)
    Text(label, style = MaterialTheme.typography.bodySmall)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Characters(characters: List<CharacterReport>) {
    Heading("Characters")
    Text("Percent right lately, and average reaction time", style = MaterialTheme.typography.bodySmall)
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        for (each in characters) {
            val needsWork = each.recent < 90u
            val outline = MaterialTheme.colorScheme.run { if (needsWork) primary else outlineVariant }
            Column(
                Modifier.width(60.dp).border(1.dp, outline, RoundedCornerShape(8.dp)).padding(6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    each.character,
                    fontFamily = FontFamily.Monospace,
                    style = MaterialTheme.typography.titleMedium,
                )
                Text("${each.recent}%", style = MaterialTheme.typography.bodySmall)
                Text(
                    each.reactionMs?.let { "${(it.toInt() / 100) / 10.0} s" } ?: "–",
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
    Text("Highlighted characters are below 90%.", style = MaterialTheme.typography.bodySmall)
}

/** One measure over time. Tap it to read a session's value. */
@Composable
private fun LineChart(
    title: String,
    sessions: List<Session>,
    value: (Session) -> Double,
    top: Double?,
    format: (Double) -> String,
) {
    if (sessions.size < 2) return
    val values = sessions.map(value)
    val highest = top ?: (values.max() * 1.2).coerceAtLeast(0.1)
    var chosen by remember(sessions.size) { mutableStateOf(sessions.lastIndex) }
    val grid = MaterialTheme.colorScheme.outlineVariant
    val surface = MaterialTheme.colorScheme.surface

    Column {
        Heading(title)
        Text(
            "${date(sessions[chosen])}: ${format(values[chosen])}",
            style = MaterialTheme.typography.bodySmall,
        )
        Row {
            Column(Modifier.width(52.dp).height(110.dp), Arrangement.SpaceBetween) {
                for (label in listOf(highest, highest / 2, 0.0)) {
                    Text(format(label), style = MaterialTheme.typography.labelSmall)
                }
            }
            Canvas(
                Modifier
                    .weight(1f)
                    .height(110.dp)
                    .padding(vertical = 7.dp, horizontal = 6.dp)
                    .semantics { contentDescription = "$title, latest ${format(values.last())}" }
                    .pointerInput(sessions.size) {
                        detectTapGestures { tap ->
                            val position = tap.x / size.width * sessions.lastIndex
                            chosen = position.roundToInt().coerceIn(sessions.indices)
                        }
                    },
            ) {
                for (i in 0..2) {
                    val y = size.height * i / 2
                    drawLine(grid, Offset(0f, y), Offset(size.width, y), 1.dp.toPx())
                }
                fun point(i: Int) = Offset(
                    size.width * i / sessions.lastIndex,
                    size.height * (1 - values[i] / highest).toFloat(),
                )
                val line = Path().apply {
                    moveTo(point(0).x, point(0).y)
                    for (i in 1..sessions.lastIndex) lineTo(point(i).x, point(i).y)
                }
                val stroke = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round)
                drawPath(line, ChartLine, style = stroke)
                drawCircle(surface, 6.dp.toPx(), point(chosen))
                drawCircle(ChartLine, 4.dp.toPx(), point(chosen))
            }
        }
    }
}

@Composable
private fun History(sessions: List<Session>) {
    Heading("Latest sessions")
    for (session in sessions.takeLast(20).asReversed()) {
        val result = when (session.mode) {
            Mode.SEND -> "${session.score}% timing, ${session.wpm.roundToInt()} WPM"
            else -> "${session.correct} of ${session.sent} right"
        }
        Row {
            Text(date(session), Modifier.weight(1.4f), style = MaterialTheme.typography.bodySmall)
            Text(
                session.mode.name.lowercase().replaceFirstChar(Char::uppercase),
                Modifier.weight(0.6f),
                style = MaterialTheme.typography.bodySmall,
            )
            Text(result, Modifier.weight(1.4f), style = MaterialTheme.typography.bodySmall)
        }
    }
}

private fun date(session: Session): String =
    DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT)
        .format(Date(session.at.toLong() * 1000))
