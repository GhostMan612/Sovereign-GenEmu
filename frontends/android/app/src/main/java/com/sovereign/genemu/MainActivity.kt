package com.sovereign.genemu

import android.content.Context
import android.hardware.input.InputManager
import android.net.Uri
import android.os.Bundle
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import java.io.ByteArrayOutputStream
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import java.util.Locale

class MainActivity : ComponentActivity(), InputManager.InputDeviceListener {
    private lateinit var engine: EmulatorEngine
    private var inputManager: InputManager? = null

    private var loadedTitle by mutableStateOf<String?>(null)
    private var statusMessage by mutableStateOf("Offline clean-room Genesis core ready")
    private var liveFps by mutableDoubleStateOf(0.0)
    private var hasExternalGamepad by mutableStateOf(false)
    private var showSettings by mutableStateOf(false)
    private var crtEnabled by mutableStateOf(false)

    private var activeGamepadMask = 0
    private var activeDpadTouchMask = 0
    private var activeFaceTouchMask by mutableIntStateOf(0)

    private val openRomLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            loadRomFromSafUri(uri)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        engine = EmulatorEngine(filesDir) { fps, _ ->
            runOnUiThread { liveFps = fps }
        }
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
                    background = Color(0xFF0B101A),
                    surface = Color(0xFF141C2B),
                )
            ) {
                GenEmuScreen()
            }
        }
    }

    override fun onResume() {
        super.onResume()
        hasExternalGamepad = InputMapper.hasExternalGamepad()
        engine.resume()
    }

    override fun onPause() {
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
            statusMessage = "${summary.region} • ${summary.crc32Hex}"
            engine.resume()
        } else {
            statusMessage = "Unsupported or invalid Genesis ROM"
        }
    }

    private fun launchCleanRoomDemo() {
        val summary = engine.loadRom(ByteArray(0))
        if (summary != null) {
            loadedTitle = summary.title
            statusMessage = "${summary.region} • ${summary.crc32Hex}"
            engine.resume()
        }
    }

    private fun syncTouchMask() {
        engine.setTouchButtons(activeDpadTouchMask or activeFaceTouchMask)
    }

    @Composable
    private fun GenEmuScreen() {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color(0xFF0B101A))
        ) {
            if (loadedTitle == null) {
                Column(
                    modifier = Modifier
                        .align(Alignment.Center)
                        .padding(24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = "Sovereign GenEmu",
                        color = Color.White,
                        fontSize = 26.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = statusMessage,
                        color = Color(0xFF94A3B8),
                        fontSize = 13.sp,
                    )
                    Spacer(Modifier.height(24.dp))
                    Button(
                        onClick = { openRomLauncher.launch(arrayOf("*/*")) },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text("Open ROM (SAF)")
                    }
                    Spacer(Modifier.height(12.dp))
                    OutlinedButton(
                        onClick = { launchCleanRoomDemo() },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text("Run Clean-Room Demo")
                    }
                }
            } else {
                AndroidView(
                    factory = { ctx -> createEmulatorGlView(ctx, engine) },
                    modifier = Modifier.fillMaxSize(),
                )

                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .systemBarsPadding()
                ) {
                    // Restrained top HUD pill (tucks secondary actions inside Menu)
                    Row(
                        modifier = Modifier
                            .align(Alignment.TopCenter)
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = if (liveFps > 0.0) {
                                String.format(Locale.ROOT, "%s  •  %.1f fps  •  %s", loadedTitle, liveFps, statusMessage)
                            } else {
                                "${loadedTitle ?: ""}  •  $statusMessage"
                            },
                            color = Color(0xFFE2E8F0),
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier
                                .weight(1f, fill = false)
                                .padding(end = 8.dp)
                                .clip(RoundedCornerShape(8.dp))
                                .background(Color(0x990B101A))
                                .padding(horizontal = 10.dp, vertical = 5.dp),
                        )
                        OutlinedButton(
                            onClick = { showSettings = !showSettings },
                            shape = RoundedCornerShape(8.dp),
                            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                        ) {
                            Text(if (showSettings) "Close" else "Menu", fontSize = 12.sp)
                        }
                    }

                    if (showSettings) {
                        val menuPad = PaddingValues(horizontal = 10.dp, vertical = 4.dp)
                        Row(
                            modifier = Modifier
                                .align(Alignment.TopEnd)
                                .padding(top = 56.dp, end = 12.dp)
                                .clip(RoundedCornerShape(10.dp))
                                .background(Color(0xDD141C2B))
                                .padding(8.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Button(
                                onClick = {
                                    showSettings = false
                                    openRomLauncher.launch(arrayOf("*/*"))
                                },
                                contentPadding = menuPad,
                            ) { Text("ROM", fontSize = 11.sp) }
                            Button(
                                onClick = {
                                    statusMessage = if (engine.quickSave()) "State saved" else "Save failed"
                                },
                                contentPadding = menuPad,
                            ) { Text("Save", fontSize = 11.sp) }
                            Button(
                                onClick = {
                                    statusMessage = if (engine.quickLoad()) "State loaded" else "No state"
                                },
                                contentPadding = menuPad,
                            ) { Text("Load", fontSize = 11.sp) }
                            Button(
                                onClick = {
                                    crtEnabled = !crtEnabled
                                    engine.crtScanlinesEnabled = crtEnabled
                                },
                                contentPadding = menuPad,
                            ) { Text(if (crtEnabled) "CRT: ON" else "CRT: OFF", fontSize = 11.sp) }
                            Button(
                                onClick = { engine.resetSoft() },
                                contentPadding = menuPad,
                            ) { Text("Reset", fontSize = 11.sp) }
                        }
                    }

                    // Auto-hiding translucent 6-button touch overlay when Bluetooth/USB HID gamepad is absent
                    if (!hasExternalGamepad) {
                        TouchOverlay(
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 10.dp),
                        )
                    }
                }
            }
        }
    }

    @Composable
    private fun TouchOverlay(modifier: Modifier = Modifier) {
        Column(
            modifier = modifier,
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            // Compact centered Mode / Start pills above main thumb row (fits cleanly in 411dp portrait & landscape)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                TouchPillButton("MODE", InputMapper.BTN_MODE)
                TouchPillButton("START", InputMapper.BTN_START)
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.Bottom,
            ) {
                // 8-way touch D-pad
                Box(
                    modifier = Modifier
                        .size(116.dp)
                        .clip(CircleShape)
                        .background(Color(0x661E293B))
                        .pointerInput(Unit) {
                            detectDragGestures(
                                onDragEnd = {
                                    activeDpadTouchMask = 0
                                    syncTouchMask()
                                },
                                onDragCancel = {
                                    activeDpadTouchMask = 0
                                    syncTouchMask()
                                },
                                onDrag = { change, _ ->
                                    val cx = size.width / 2f
                                    val cy = size.height / 2f
                                    val nx = ((change.position.x - cx) / cx).coerceIn(-1f, 1f)
                                    val ny = ((change.position.y - cy) / cy).coerceIn(-1f, 1f)
                                    activeDpadTouchMask = InputMapper.dpadTouchToMask(nx, ny)
                                    syncTouchMask()
                                },
                            )
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Text("D-PAD", color = Color(0xCCFFFFFF), fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                }

                // 6-button cluster (X Y Z over A B C)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        TouchRoundButton("X", InputMapper.BTN_X)
                        TouchRoundButton("Y", InputMapper.BTN_Y)
                        TouchRoundButton("Z", InputMapper.BTN_Z)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        TouchRoundButton("A", InputMapper.BTN_A)
                        TouchRoundButton("B", InputMapper.BTN_B)
                        TouchRoundButton("C", InputMapper.BTN_C)
                    }
                }
            }
        }
    }

    @Composable
    private fun TouchRoundButton(label: String, bit: Int) {
        val pressed = (activeFaceTouchMask and bit) != 0
        Box(
            modifier = Modifier
                .size(42.dp)
                .clip(CircleShape)
                .background(if (pressed) Color(0xCC38BDF8) else Color(0x771E293B))
                .pointerInput(bit) {
                    detectTapGestures(
                        onPress = {
                            activeFaceTouchMask = activeFaceTouchMask or bit
                            syncTouchMask()
                            tryAwaitRelease()
                            activeFaceTouchMask = activeFaceTouchMask and bit.inv()
                            syncTouchMask()
                        }
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            Text(label, color = Color.White, fontSize = 13.sp, fontWeight = FontWeight.Bold)
        }
    }

    @Composable
    private fun TouchPillButton(label: String, bit: Int) {
        val pressed = (activeFaceTouchMask and bit) != 0
        Box(
            modifier = Modifier
                .width(58.dp)
                .height(28.dp)
                .clip(RoundedCornerShape(8.dp))
                .background(if (pressed) Color(0xCC38BDF8) else Color(0x771E293B))
                .pointerInput(bit) {
                    detectTapGestures(
                        onPress = {
                            activeFaceTouchMask = activeFaceTouchMask or bit
                            syncTouchMask()
                            tryAwaitRelease()
                            activeFaceTouchMask = activeFaceTouchMask and bit.inv()
                            syncTouchMask()
                        }
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            Text(label, color = Color(0xFFE2E8F0), fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}
