package io.github.apollox939.morselink

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp

private val Colors = darkColorScheme(
    primary = Color(0xFFFFC145),
    onPrimary = Color(0xFF2A1D00),
    secondaryContainer = Color(0xFF5A430C),
    onSecondaryContainer = Color(0xFFFFE2A8),
    background = Color(0xFF0E1A26),
    surface = Color(0xFF0E1A26),
    surfaceVariant = Color(0xFF1D3247),
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MorseScreen(model: MorseViewModel, onNetworkChange: (Boolean) -> Unit) {
    MaterialTheme(colorScheme = Colors) {
        Surface(Modifier.fillMaxSize()) {
            Column(
                Modifier.safeDrawingPadding().padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                PrimaryTabRow(if (model.isTraining) 1 else 0) {
                    val idle = MaterialTheme.colorScheme.onSurfaceVariant
                    Tab(
                        !model.isTraining,
                        { model.openTraining(false) },
                        text = { Text("Talk") },
                        unselectedContentColor = idle,
                    )
                    Tab(
                        model.isTraining,
                        { model.openTraining(true) },
                        text = { Text("Train") },
                        unselectedContentColor = idle,
                    )
                }
                if (model.isTraining) {
                    TrainingScreen(model, Modifier.weight(1f))
                } else {
                    Switches(model, onNetworkChange)
                    if (!model.networkOn) ConnectionFields(model)
                    Messages(model, Modifier.weight(1f))
                    TextButton(model::eraseWord, Modifier.align(Alignment.End)) {
                        Text("Erase word")
                    }
                    OutputOptions(model, "Play received code as")
                    KeyerOptions(model)
                    // The keyboard needs the space, and nobody keys while typing.
                    if (!WindowInsets.isImeVisible) Keys(model)
                }
            }
        }
    }
}

@Composable
private fun Switches(model: MorseViewModel, onNetworkChange: (Boolean) -> Unit) {
    val link by model.link.collectAsState()
    val torchProblem by model.torchProblem.collectAsState()
    val networkStatus = model.problem ?: when (val current = link) {
        Link.Offline -> "Off"
        Link.Connecting -> "Connecting…"
        is Link.Retrying -> "Retrying: ${current.reason}"
        Link.Online -> {
            val others = model.peers.joinToString().ifEmpty { "nobody else yet" }
            "In ${model.settings.channel.trim()} with $others"
        }
    }
    val lightStatus = when {
        !model.hasTorch -> "This phone has no flashlight"
        torchProblem != null -> torchProblem.orEmpty()
        model.lightOn -> "Flashes what you key"
        else -> "Off"
    }
    LabeledSwitch("Network", networkStatus, model.networkOn, true, onNetworkChange)
    LabeledSwitch("Line of sight", lightStatus, model.lightOn, model.hasTorch, model::turnLight)
}

@Composable
private fun LabeledSwitch(
    label: String,
    status: String,
    checked: Boolean,
    enabled: Boolean,
    onChange: (Boolean) -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.titleMedium)
            Text(status, style = MaterialTheme.typography.bodySmall)
        }
        Switch(checked, onChange, enabled = enabled)
    }
}

@Composable
private fun ConnectionFields(model: MorseViewModel) {
    val settings = model.settings
    val plain = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri)
    OutlinedTextField(
        settings.server,
        { model.update { copy(server = it) } },
        Modifier.fillMaxWidth(),
        label = { Text("Server") },
        placeholder = { Text("192.168.1.5") },
        singleLine = true,
        keyboardOptions = plain,
    )
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(
            settings.callsign,
            { model.update { copy(callsign = it) } },
            Modifier.weight(1f),
            label = { Text("Callsign") },
            singleLine = true,
            keyboardOptions = plain.copy(
                keyboardType = KeyboardType.Text,
                capitalization = KeyboardCapitalization.Characters,
            ),
        )
        OutlinedTextField(
            settings.channel,
            { model.update { copy(channel = it) } },
            Modifier.weight(1f),
            label = { Text("Channel") },
            singleLine = true,
            keyboardOptions = plain.copy(keyboardType = KeyboardType.Text),
        )
    }
}

@Composable
private fun Messages(model: MorseViewModel, modifier: Modifier) {
    val list = rememberLazyListState()
    LaunchedEffect(model.lines.size, model.lines.lastOrNull()) {
        if (model.lines.isNotEmpty()) list.scrollToItem(model.lines.lastIndex, Int.MAX_VALUE / 2)
    }
    LazyColumn(modifier.fillMaxWidth(), list, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        items(model.lines) { line ->
            Column {
                Text(
                    line.from ?: "You",
                    color = MaterialTheme.colorScheme.primary,
                    style = MaterialTheme.typography.labelMedium,
                )
                Text(line.text, style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
}

@Composable
fun OutputOptions(model: MorseViewModel, label: String) {
    val settings = model.settings
    Text(label, style = MaterialTheme.typography.labelMedium)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (output in Output.entries) {
            FilterChip(
                selected = output in settings.outputs,
                onClick = { model.update { copy(outputs = outputs.toggle(output)) } },
                label = { Text(output.label) },
                enabled = output in model.availableOutputs,
            )
        }
    }
}

@Composable
fun KeyerOptions(model: MorseViewModel) {
    val settings = model.settings
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FilterChip(
            selected = !settings.twoButtons,
            onClick = { model.update { copy(twoButtons = false) } },
            label = { Text("1 button") },
        )
        FilterChip(
            selected = settings.twoButtons,
            onClick = { model.update { copy(twoButtons = true) } },
            label = { Text("2 buttons") },
        )
        SpeedField("WPM", settings.wpm, model.speeds) { model.update { copy(wpm = it) } }
    }
}

@Composable
fun SpeedField(
    label: String,
    wpm: Int,
    speeds: IntRange,
    modifier: Modifier = Modifier.width(140.dp),
    onChange: (Int) -> Unit,
) {
    var text by rememberSaveable { mutableStateOf(wpm.toString()) }
    OutlinedTextField(
        text,
        { input ->
            text = input.filter(Char::isDigit).take(2)
            text.toIntOrNull()?.takeIf { it in speeds }?.let(onChange)
        },
        modifier,
        label = { Text("$label (${speeds.first}–${speeds.last})") },
        isError = text.toIntOrNull() !in speeds,
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
    )
}

@Composable
fun Keys(model: MorseViewModel) {
    Row(Modifier.height(200.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        val key = Modifier.weight(1f).fillMaxHeight()
        if (model.settings.twoButtons) {
            Key("dit  •", key.clickAction(model::tapDit), onPress = { model.tapDit() })
            Key("dah  —", key.clickAction(model::tapDah), onPress = { model.tapDah() })
        } else {
            Key("Hold to key", key, onPress = model::press, onRelease = model::release)
        }
    }
}

/** Lets screen readers use a key that otherwise reacts to raw touches. */
private fun Modifier.clickAction(action: () -> Unit) = semantics {
    role = Role.Button
    onClick {
        action()
        true
    }
}

/** Reacts the moment it is touched, and reports touch times for accurate lengths. */
@Composable
private fun Key(
    label: String,
    modifier: Modifier,
    onPress: (Long) -> Unit,
    onRelease: (Long) -> Unit = {},
) {
    val currentPress by rememberUpdatedState(onPress)
    val currentRelease by rememberUpdatedState(onRelease)
    var down by remember { mutableStateOf(false) }
    val color = if (down) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceVariant
    val textColor = if (down) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface
    Box(
        modifier
            .clip(RoundedCornerShape(24.dp))
            .background(color)
            .pointerInput(Unit) {
                awaitEachGesture {
                    val touch = awaitFirstDown()
                    touch.consume()
                    var end: Long? = null
                    down = true
                    currentPress(touch.uptimeMillis)
                    try {
                        while (end == null) {
                            val change = awaitPointerEvent().changes.find { it.id == touch.id }
                            if (change == null || !change.pressed) {
                                end = change?.uptimeMillis ?: SystemClock.uptimeMillis()
                            }
                        }
                    } finally {
                        down = false
                        currentRelease(end ?: SystemClock.uptimeMillis())
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = textColor, style = MaterialTheme.typography.headlineSmall)
    }
}
