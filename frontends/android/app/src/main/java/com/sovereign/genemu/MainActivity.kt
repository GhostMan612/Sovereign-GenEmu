package com.sovereign.genemu

import android.content.Context
import android.hardware.input.InputManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowManager
import java.io.ByteArrayOutputStream
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

class MainActivity : ComponentActivity(), InputManager.InputDeviceListener {
    private lateinit var engine: EmulatorEngine
    private var inputManager: InputManager? = null

    private var loadedTitle by mutableStateOf<String?>(null)
    private var statusMessage by mutableStateOf("Offline clean-room Genesis core ready")
    private var regionLabel by mutableStateOf("")
    private var crc32Hex by mutableStateOf("")
    private var liveFps by mutableDoubleStateOf(0.0)
    private var hasExternalGamepad by mutableStateOf(false)
    private var crtEnabled by mutableStateOf(false)
    private var sixButtonMode by mutableStateOf(true)
    private var inwardOverlay by mutableStateOf(true)

    private var activeGamepadMask = 0

    private val openRomLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            loadRomFromSafUri(uri)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Keep the display awake while the emulator is in the foreground (auto-released when backgrounded).
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        applyImmersiveFullscreen()
        engine = EmulatorEngine(filesDir) { fps, _ ->
            runOnUiThread { liveFps = fps }
        }
        val uiPrefs = getSharedPreferences(UI_PREFS, MODE_PRIVATE)
        sixButtonMode = uiPrefs.getBoolean(KEY_SIX_BUTTON_MODE, true)
        inwardOverlay = uiPrefs.getBoolean(KEY_INWARD_OVERLAY, true)
        engine.setSixButtonPad(sixButtonMode)
        hasExternalGamepad = InputMapper.hasExternalGamepad()
        inputManager = getSystemService(Context.INPUT_SERVICE) as? InputManager
        inputManager?.registerInputDeviceListener(this, null)

        if (intent?.getBooleanExtra("demo", false) == true) {
            launchCleanRoomDemo()
        }

        setContent {
            MaterialTheme(
                colorScheme = darkColorScheme(
                    primary = Color(0xFF38BDF8),
                    background = Color(0xFF05070B),
                    surface = Color(0xFF141C2B),
                )
            ) {
                GenEmuScreen()
            }
        }
    }

    /** Sticky immersive fullscreen + short-edges cutout layout (`WO-013`). */
    private fun applyImmersiveFullscreen() {
        WindowCompat.setDecorFitsSystemWindows(window, false)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller.hide(WindowInsetsCompat.Type.systemBars())
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applyImmersiveFullscreen()
        }
    }

    override fun onResume() {
        super.onResume()
        applyImmersiveFullscreen()
        hasExternalGamepad = InputMapper.hasExternalGamepad()
        engine.resume()
    }

    override fun onPause() {
        engine.setTouchButtons(0)
        engine.pause()
        super.onPause()
    }

    override fun onDestroy() {
        inputManager?.unregisterInputDeviceListener(this)
        engine.destroy()
        super.onDestroy()
    }

    override fun onInputDeviceAdded(deviceId: Int) {
        hasExternalGamepad = InputMapper.hasExternalGamepad()
    }

    override fun onInputDeviceRemoved(deviceId: Int) {
        hasExternalGamepad = InputMapper.hasExternalGamepad()
    }

    override fun onInputDeviceChanged(deviceId: Int) {
        hasExternalGamepad = InputMapper.hasExternalGamepad()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val bit = InputMapper.keyCodeToGenesisMask(event.keyCode)
        if (bit != 0) {
            activeGamepadMask = if (event.action == KeyEvent.ACTION_DOWN) {
                activeGamepadMask or bit
            } else {
                activeGamepadMask and bit.inv()
            }
            engine.setGamepadButtons(activeGamepadMask)
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        val isGamepadAxis = (event.source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK ||
            (event.source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
        if (!isGamepadAxis || event.action != MotionEvent.ACTION_MOVE) {
            return super.onGenericMotionEvent(event)
        }
        val hatX = event.getAxisValue(MotionEvent.AXIS_HAT_X)
        val hatY = event.getAxisValue(MotionEvent.AXIS_HAT_Y)
        val stickX = event.getAxisValue(MotionEvent.AXIS_X)
        val stickY = event.getAxisValue(MotionEvent.AXIS_Y)
        val x = if (kotlin.math.abs(hatX) > 0.3f) hatX else stickX
        val y = if (kotlin.math.abs(hatY) > 0.3f) hatY else stickY
        val dpadBits = InputMapper.dpadTouchToMask(x, y, 0.35f)
        activeGamepadMask = (activeGamepadMask and 0x0FF0) or dpadBits
        engine.setGamepadButtons(activeGamepadMask)
        return true
    }

    private fun readBoundedRomBytes(uri: Uri): ByteArray? {
        val maxBytes = 10 * 1024 * 1024 // Matches genemu_core::rom::MAX_ROM_BYTES
        return runCatching {
            contentResolver.openInputStream(uri)?.use { input ->
                val out = ByteArrayOutputStream()
                val chunk = ByteArray(8192)
                var total = 0
                while (true) {
                    val read = input.read(chunk)
                    if (read <= 0) break
                    total += read
                    if (total > maxBytes) return@use null
                    out.write(chunk, 0, read)
                }
                out.toByteArray()
            }
        }.getOrNull()
    }

    private fun loadRomFromSafUri(uri: Uri) {
        val bytes = readBoundedRomBytes(uri)
        if (bytes == null) {
            statusMessage = "Unable to read ROM (or file exceeds 10 MB limit)"
            return
        }
        val summary = engine.loadRom(bytes)
        if (summary != null) {
            loadedTitle = summary.title.ifBlank { "Genesis ROM" }
            regionLabel = summary.region
            crc32Hex = summary.crc32Hex
            statusMessage = "${summary.region} • ${summary.crc32Hex}"
            engine.setSixButtonPad(sixButtonMode)
            engine.resume()
        } else {
            statusMessage = "Unsupported or invalid Genesis ROM"
        }
    }

    private fun launchCleanRoomDemo() {
        val summary = engine.loadRom(ByteArray(0))
        if (summary != null) {
            loadedTitle = summary.title
            regionLabel = summary.region
            crc32Hex = summary.crc32Hex
            statusMessage = "${summary.region} • ${summary.crc32Hex}"
            engine.setSixButtonPad(sixButtonMode)
            engine.resume()
        }
    }

    private fun updateSixButtonMode(enabled: Boolean) {
        sixButtonMode = enabled
        engine.setSixButtonPad(enabled)
        getSharedPreferences(UI_PREFS, MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_SIX_BUTTON_MODE, enabled)
            .apply()
    }

    private fun updateInwardOverlay(enabled: Boolean) {
        inwardOverlay = enabled
        getSharedPreferences(UI_PREFS, MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_INWARD_OVERLAY, enabled)
            .apply()
    }

    @Composable
    private fun GenEmuScreen() {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color(0xFF05070B))
        ) {
            if (loadedTitle == null) {
                LauncherScreen()
            } else {
                SegaTouchOverlay(
                    modifier = Modifier.fillMaxSize(),
                    hudTitle = loadedTitle ?: "",
                    liveFps = liveFps,
                    regionLabel = regionLabel,
                    crc32Hex = crc32Hex,
                    statusMessage = statusMessage,
                    showTouchControls = !hasExternalGamepad,
                    sixButtonMode = sixButtonMode,
                    inwardOverlay = inwardOverlay,
                    crtEnabled = crtEnabled,
                    onOpenRom = { openRomLauncher.launch(arrayOf("*/*")) },
                    onQuickSave = {
                        statusMessage = if (engine.quickSave()) "State saved" else "Save failed"
                    },
                    onQuickLoad = {
                        statusMessage = if (engine.quickLoad()) "State loaded" else "No state"
                    },
                    onToggleCrt = {
                        crtEnabled = !crtEnabled
                        engine.crtScanlinesEnabled = crtEnabled
                    },
                    onToggleInwardOverlay = { updateInwardOverlay(!inwardOverlay) },
                    onReset = {
                        engine.resetSoft()
                        statusMessage = "Soft reset"
                    },
                    onToggleSixButtonMode = { updateSixButtonMode(!sixButtonMode) },
                    onTouchMaskChange = { engine.setTouchButtons(it) },
                ) {
                    AndroidView(
                        factory = { ctx -> createEmulatorGlView(ctx, engine) },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }
    }

    @Composable
    private fun LauncherScreen() {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(20.dp),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                modifier = Modifier
                    .widthIn(max = 480.dp)
                    .clip(RoundedCornerShape(18.dp))
                    .background(Color(0xFF0F1622))
                    .padding(horizontal = 24.dp, vertical = 20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    text = "Sovereign GenEmu",
                    color = Color.White,
                    fontSize = 24.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    text = "Clean-room Sega Genesis emulator • Offline",
                    color = Color(0xFF94A3B8),
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(6.dp))
                Text(
                    text = statusMessage,
                    color = Color(0xFF94A3B8),
                    fontSize = 12.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(16.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Button(
                        onClick = { openRomLauncher.launch(arrayOf("*/*")) },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text("Open ROM (SAF)")
                    }
                    OutlinedButton(
                        onClick = { launchCleanRoomDemo() },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text("Run Clean-Room Demo")
                    }
                }
                Spacer(Modifier.height(10.dp))
                Text(
                    text = "Landscape • Immersive fullscreen • Zero network/storage permissions",
                    color = Color(0xFF64748B),
                    fontSize = 10.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }

    companion object {
        private const val UI_PREFS = "genemu_ui"
        private const val KEY_SIX_BUTTON_MODE = "six_button_mode"
        private const val KEY_INWARD_OVERLAY = "inward_overlay"
    }
}
