package io.github.apollox939.morselink

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels

class MainActivity : ComponentActivity() {
    private val model: MorseViewModel by viewModels()

    // Connect even if refused, because servers outside the local network still work.
    private val askForLocalNetwork =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) {
            model.turnNetwork(true)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
        )
        setContent { MorseScreen(model, onNetworkChange = ::turnNetwork) }
    }

    override fun onStart() {
        super.onStart()
        model.startKeying()
    }

    override fun onStop() {
        model.stopKeying()
        super.onStop()
    }

    private fun turnNetwork(on: Boolean) {
        val needsPermission = Build.VERSION.SDK_INT >= 37 &&
            checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) !=
            PackageManager.PERMISSION_GRANTED
        if (on && needsPermission) {
            askForLocalNetwork.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
        } else {
            model.turnNetwork(on)
        }
    }
}
