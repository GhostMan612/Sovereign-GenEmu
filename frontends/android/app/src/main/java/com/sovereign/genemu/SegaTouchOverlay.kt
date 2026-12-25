package com.sovereign.genemu

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Pure Sega controller geometry, 3-column bezel math, arc placement and 8-way radial D-pad
 * mapping (`WO-013`). Kept free of Android/Compose types so JVM unit tests exercise the exact
 * layout and touch-sector rules used on-device.
 */
object SegaLayout {
    const val VIEWPORT_ASPECT = 4f / 3f
    const val MIN_BEZEL_WIDTH_DP = 172f
    // Original thumb-zone vertical center: controls sit ~62% down the screen.
    const val THUMB_CENTER_FRACTION = 0.62f
    /** Horizontal inward shift from each bezel's center toward the screen center. */
    const val CONTROL_INWARD_SHIFT_DP = 48f

    const val DPAD_DIAMETER_DP = 156f
    const val DPAD_DEADZONE = 0.18f
    const val DIAGONAL_HALF_SECTOR_DEG = 25f

    const val ARC_SWEEP_DEG = 20f
    const val ABC_DIAMETER_DP = 54f
    const val XYZ_DIAMETER_DP = 44f
    const val ABC_3BUTTON_DIAMETER_DP = 60f
    const val DEFAULT_HIT_SLOP_DP = 5f

    data class Columns(
        val viewportWidthDp: Float,
        val viewportHeightDp: Float,
        val bezelWidthDp: Float,
    )

    /** Computes the strict `Left Bezel | Centered 4:3 Viewport | Right Bezel` split. */
    fun computeColumns(
        widthDp: Float,
        heightDp: Float,
        minBezelDp: Float = MIN_BEZEL_WIDTH_DP,
    ): Columns {
        val w = widthDp.coerceAtLeast(1f)
        val h = heightDp.coerceAtLeast(1f)
        val fullHeightViewportW = h * VIEWPORT_ASPECT
        val availableForViewport = (w - 2f * minBezelDp).coerceAtLeast(1f)
        val viewportW = minOf(fullHeightViewportW, availableForViewport)
        val viewportH = viewportW / VIEWPORT_ASPECT
        val bezelW = ((w - viewportW) / 2f).coerceAtLeast(0f)
        return Columns(viewportWidthDp = viewportW, viewportHeightDp = viewportH, bezelWidthDp = bezelW)
    }

    /** D-pad center X shifted inward from the left bezel center toward the window center. */
    fun leftControlCenterXDp(bezelWidthDp: Float): Float = bezelWidthDp / 2f + CONTROL_INWARD_SHIFT_DP

    /** Face cluster center X shifted inward from the right bezel center toward the window center. */
    fun rightControlCenterXDp(windowWidthDp: Float, bezelWidthDp: Float): Float =
        windowWidthDp - bezelWidthDp / 2f - CONTROL_INWARD_SHIFT_DP

    /** Classic side-bezel D-pad center, respecting the left display cutout inset. */
    fun bezelDpadCenterXDp(bezelWidthDp: Float, cutoutLeftDp: Float): Float {
        val available = (bezelWidthDp - cutoutLeftDp).coerceAtLeast(1f)
        return cutoutLeftDp + available / 2f
    }

    /** Classic side-bezel face-cluster center, respecting the right display cutout inset. */
    fun bezelFaceCenterXDp(windowWidthDp: Float, bezelWidthDp: Float, cutoutRightDp: Float): Float {
        val available = (bezelWidthDp - cutoutRightDp).coerceAtLeast(1f)
        return windowWidthDp - bezelWidthDp + available / 2f
    }

    /** Scale factor keeping the face cluster inside the available horizontal span. */
    fun faceClusterScale(clusterWidthDp: Float, availableWidthDp: Float): Float =
        minOf(1f, ((availableWidthDp - 4f) / clusterWidthDp).coerceAtLeast(0.4f))

    /** Sega disc diameter: spec 148-160 dp on phones, shrinking defensively on tiny displays. */
    fun dpadDiameterDp(bezelWidthDp: Float, bezelHeightDp: Float): Float {
        val byWidth = (bezelWidthDp - 8f).coerceAtLeast(72f)
        val byHeight = (bezelHeightDp * 0.46f).coerceAtLeast(72f)
        return minOf(DPAD_DIAMETER_DP, byWidth, byHeight)
    }

    data class FaceButton(
        val bit: Int,
        val label: String,
        val centerXDp: Float,
        val centerYDp: Float,
        val diameterDp: Float,
    )

    data class FaceCluster(
        val buttons: List<FaceButton>,
        val widthDp: Float,
        val heightDp: Float,
    ) {
        fun button(bit: Int): FaceButton = buttons.first { it.bit == bit }
    }

    /**
     * Builds the Sega 6-button arc (or the 3-button variant) shifted so the cluster bounding box
     * starts at `(0, 0)`.
     *
     * Bottom arc `A/B/C` sweeps upward to the right by [ARC_SWEEP_DEG] with a gentle concave-up
     * bow (`A` lowest-left, `B` mid-height, `C` highest-right). Top arc `X/Y/Z` follows the exact
     * same curve directly above `A/B/C`. In 3-button mode `X/Y/Z` are omitted and `A/B/C` grow
     * to 60 dp along the same arc.
     */
    fun faceCluster(threeButtonMode: Boolean): FaceCluster {
        val rad = Math.toRadians(ARC_SWEEP_DEG.toDouble())
        val cosT = cos(rad).toFloat()
        val sinT = sin(rad).toFloat()
        val sag = 2.5f
        val spacing = if (threeButtonMode) 60f else 56f
        val bottomDia = if (threeButtonMode) ABC_3BUTTON_DIAMETER_DP else ABC_DIAMETER_DP
        val topDia = XYZ_DIAMETER_DP
        val rowGap = 55f

        fun arcPoint(t: Int): Pair<Float, Float> {
            val lx = t * spacing
            val ly = -sag * t * t
            return Pair(lx * cosT + ly * sinT, -lx * sinT + ly * cosT)
        }

        data class Raw(val bit: Int, val label: String, val x: Float, val y: Float, val dia: Float)

        val a = arcPoint(-1)
        val b = arcPoint(0)
        val c = arcPoint(1)
        val raw = mutableListOf(
            Raw(InputMapper.BTN_A, "A", a.first, a.second, bottomDia),
            Raw(InputMapper.BTN_B, "B", b.first, b.second, bottomDia),
            Raw(InputMapper.BTN_C, "C", c.first, c.second, bottomDia),
        )
        if (!threeButtonMode) {
            raw += Raw(InputMapper.BTN_X, "X", a.first, a.second - rowGap, topDia)
            raw += Raw(InputMapper.BTN_Y, "Y", b.first, b.second - rowGap, topDia)
            raw += Raw(InputMapper.BTN_Z, "Z", c.first, c.second - rowGap, topDia)
        }

        val minX = raw.minOf { it.x - it.dia / 2f }
        val maxX = raw.maxOf { it.x + it.dia / 2f }
        val minY = raw.minOf { it.y - it.dia / 2f }
        val maxY = raw.maxOf { it.y + it.dia / 2f }
        val shifted = raw.map { r ->
            FaceButton(
                bit = r.bit,
                label = r.label,
                centerXDp = r.x - minX,
                centerYDp = r.y - minY,
                diameterDp = r.dia,
            )
        }
        return FaceCluster(buttons = shifted, widthDp = maxX - minX, heightDp = maxY - minY)
    }

    /**
     * Nearest-button hit test shared by every pointer over the face cluster. Coordinates are in
     * cluster-local dp. A small radial slop lets fingers roll across buttons without lifting.
     */
    fun hitTestFaceCluster(
        xDp: Float,
        yDp: Float,
        cluster: FaceCluster,
        slopDp: Float = DEFAULT_HIT_SLOP_DP,
    ): Int {
        var bestBit = 0
        var bestScore = Float.MAX_VALUE
        for (btn in cluster.buttons) {
            val dx = xDp - btn.centerXDp
            val dy = yDp - btn.centerYDp
            val dist = hypot(dx, dy)
            val limit = btn.diameterDp / 2f + slopDp
            if (dist <= limit) {
                val score = dist / limit
                if (score < bestScore) {
                    bestScore = score
                    bestBit = btn.bit
                }
            }
        }
        return bestBit
    }

    /**
     * Continuous radial 8-way D-pad mapping. `(nx, ny)` are in disc-radius units with screen
     * `+y` pointing down. Radial deadzone is 18%; diagonal sectors are 50 degrees wide (generous
     * 45-degree diagonals) so rolling quarter-circles registers smoothly without lifting.
     */
    fun dpadTouchMask(nx: Float, ny: Float): Int {
        val radius = hypot(nx, ny)
        if (radius < DPAD_DEADZONE) return 0
        val deg = Math.toDegrees(atan2(ny.toDouble(), nx.toDouble())).toFloat()
        val angle = ((deg % 360f) + 360f) % 360f
        val sector = (angle / 45f).roundToInt() % 8
        var delta = angle - sector * 45f
        if (delta > 180f) delta -= 360f
        if (delta < -180f) delta += 360f
        val cardinalHalf = 45f - DIAGONAL_HALF_SECTOR_DEG
        val resolved = if (sector % 2 == 1) {
            if (abs(delta) <= DIAGONAL_HALF_SECTOR_DEG) sector else floorMod8(if (delta > 0f) sector + 1 else sector - 1)
        } else {
            if (abs(delta) <= cardinalHalf) sector else floorMod8(if (delta > 0f) sector + 1 else sector - 1)
        }
        return when (resolved) {
            0 -> InputMapper.BTN_RIGHT
            1 -> InputMapper.BTN_RIGHT or InputMapper.BTN_DOWN
            2 -> InputMapper.BTN_DOWN
            3 -> InputMapper.BTN_DOWN or InputMapper.BTN_LEFT
            4 -> InputMapper.BTN_LEFT
            5 -> InputMapper.BTN_LEFT or InputMapper.BTN_UP
            6 -> InputMapper.BTN_UP
            7 -> InputMapper.BTN_UP or InputMapper.BTN_RIGHT
            else -> 0
        }
    }

    private fun floorMod8(value: Int): Int = ((value % 8) + 8) % 8
}

/**
 * Full-window gameplay overlay with a centered 4:3 VDP viewport and side-bezel HUD/Menu chrome.
 * Touch controls support both an inward mode (shifted toward screen center and floating above the
 * side edges of the viewport) and a classic bezel mode (contained inside the cutout-safe bezels).
 */
@Composable
fun SegaTouchOverlay(
    hudTitle: String,
    liveFps: Double,
    regionLabel: String,
    crc32Hex: String,
    statusMessage: String,
    showTouchControls: Boolean,
    sixButtonMode: Boolean,
    inwardOverlay: Boolean,
    crtEnabled: Boolean,
    onOpenRom: () -> Unit,
    onQuickSave: () -> Unit,
    onQuickLoad: () -> Unit,
    onToggleCrt: () -> Unit,
    onToggleInwardOverlay: () -> Unit,
    onReset: () -> Unit,
    onToggleSixButtonMode: () -> Unit,
    onTouchMaskChange: (Int) -> Unit,
    modifier: Modifier = Modifier,
    viewport: @Composable () -> Unit,
) {
    var dpadMask by remember { mutableIntStateOf(0) }
    var modeMask by remember { mutableIntStateOf(0) }
    var startMask by remember { mutableIntStateOf(0) }
    var faceMask by remember { mutableIntStateOf(0) }
    val currentOnTouchMaskChange by rememberUpdatedState(onTouchMaskChange)

    fun publishTouchMask() {
        currentOnTouchMaskChange(dpadMask or modeMask or startMask or faceMask)
    }

    LaunchedEffect(showTouchControls) {
        if (!showTouchControls) {
            dpadMask = 0
            modeMask = 0
            startMask = 0
            faceMask = 0
            currentOnTouchMaskChange(0)
        }
    }
    DisposableEffect(Unit) {
        onDispose { currentOnTouchMaskChange(0) }
    }
    var menuOpen by remember { mutableStateOf(false) }

    BoxWithConstraints(
        modifier = modifier.background(Brush.verticalGradient(listOf(Color(0xFF090D14), Color(0xFF030509)))),
    ) {
        val columns = SegaLayout.computeColumns(maxWidth.value, maxHeight.value)

        // 1. Centered 4:3 VDP viewport.
        Box(
            modifier = Modifier
                .align(Alignment.Center)
                .width(columns.viewportWidthDp.dp)
                .height(columns.viewportHeightDp.dp)
                .background(Color.Black),
        ) {
            viewport()
        }

        // 2. Side-bezel chrome: compact HUD on the left, Menu button/panel on the right.
        Row(
            modifier = Modifier.fillMaxSize(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SegaLeftHud(
                hudTitle = hudTitle,
                liveFps = liveFps,
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight(),
            )
            Spacer(
                modifier = Modifier
                    .width(columns.viewportWidthDp.dp)
                    .fillMaxHeight(),
            )
            SegaRightBezel(
                hudTitle = hudTitle,
                sixButtonMode = sixButtonMode,
                inwardOverlay = inwardOverlay,
                crtEnabled = crtEnabled,
                regionLabel = regionLabel,
                crc32Hex = crc32Hex,
                statusMessage = statusMessage,
                menuOpen = menuOpen,
                onToggleMenu = { menuOpen = !menuOpen },
                onCloseMenu = { menuOpen = false },
                onOpenRom = onOpenRom,
                onQuickSave = onQuickSave,
                onQuickLoad = onQuickLoad,
                onToggleCrt = onToggleCrt,
                onToggleInwardOverlay = onToggleInwardOverlay,
                onReset = onReset,
                onToggleSixButtonMode = onToggleSixButtonMode,
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight(),
            )
        }

        // 3. Touch controls drawn above the viewport in either inward or classic bezel mode.
        if (showTouchControls) {
            SegaControlsOverlay(
                columns = columns,
                windowWidthDp = maxWidth.value,
                windowHeightDp = maxHeight.value,
                sixButtonMode = sixButtonMode,
                inwardOverlay = inwardOverlay,
                showFaceControls = !menuOpen,
                dpadMask = dpadMask,
                modeMask = modeMask,
                startMask = startMask,
                faceMask = faceMask,
                onDpadMaskChange = { next ->
                    dpadMask = next
                    publishTouchMask()
                },
                onModeMaskChange = { next ->
                    modeMask = next
                    publishTouchMask()
                },
                onStartMaskChange = { next ->
                    startMask = next
                    publishTouchMask()
                },
                onFaceMaskChange = { next ->
                    faceMask = next
                    publishTouchMask()
                },
            )
        }
    }
}

@Composable
private fun SegaLeftHud(
    hudTitle: String,
    liveFps: Double,
    modifier: Modifier = Modifier,
) {
    BoxWithConstraints(
        modifier = modifier.windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Left)),
    ) {
        val widthDp = maxWidth.value
        val hudText = if (hudTitle.isBlank()) "NO ROM" else hudTitle.uppercase(Locale.ROOT)
        val fpsText = if (liveFps > 0.0) {
            String.format(Locale.ROOT, "%.1f fps", liveFps)
        } else {
            "--.- fps"
        }
        Column(
            modifier = Modifier
                .align(Alignment.TopStart)
                .padding(start = 8.dp, top = 10.dp, end = 6.dp)
                .widthIn(max = (widthDp - 14f).coerceAtLeast(40f).dp)
                .clip(RoundedCornerShape(10.dp))
                .background(Color(0xB80C121B))
                .border(1.dp, Color(0x1FFFFFFF), RoundedCornerShape(10.dp))
                .padding(horizontal = 8.dp, vertical = 5.dp),
        ) {
            Text(
                text = hudText,
                color = Color(0xFFF8FAFC),
                fontSize = 10.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 0.5.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = fpsText,
                color = Color(0xFF7DD3FC),
                fontSize = 10.sp,
                fontWeight = FontWeight.SemiBold,
                letterSpacing = 0.3.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * Touch controls layer. In inward mode the D-pad and face cluster float above the viewport edges,
 * shifted toward screen center; in classic mode they stay fully inside their cutout-safe bezels.
 * Both modes keep the original ~62% vertical thumb-zone placement.
 */
@Composable
private fun SegaControlsOverlay(
    columns: SegaLayout.Columns,
    windowWidthDp: Float,
    windowHeightDp: Float,
    sixButtonMode: Boolean,
    inwardOverlay: Boolean,
    showFaceControls: Boolean,
    dpadMask: Int,
    modeMask: Int,
    startMask: Int,
    faceMask: Int,
    onDpadMaskChange: (Int) -> Unit,
    onModeMaskChange: (Int) -> Unit,
    onStartMaskChange: (Int) -> Unit,
    onFaceMaskChange: (Int) -> Unit,
) {
    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    val cutout = WindowInsets.displayCutout
    val cutoutLeftDp = with(density) { cutout.getLeft(density, layoutDirection).toDp().value }
    val cutoutRightDp = with(density) { cutout.getRight(density, layoutDirection).toDp().value }
    val minSafeX = cutoutLeftDp + 2f
    val maxSafeX = (windowWidthDp - cutoutRightDp - 2f).coerceAtLeast(minSafeX)

    val leftAvailableDp = (columns.bezelWidthDp - cutoutLeftDp).coerceAtLeast(1f)
    val rightAvailableDp = (columns.bezelWidthDp - cutoutRightDp).coerceAtLeast(1f)

    Box(modifier = Modifier.fillMaxSize()) {
        // Sega 8-way disc: 156 dp inward mode, or classic cutout-fit disc inside the left bezel.
        val dpadSize = if (inwardOverlay) {
            SegaLayout.dpadDiameterDp(columns.bezelWidthDp, windowHeightDp)
        } else {
            SegaLayout.dpadDiameterDp(leftAvailableDp, windowHeightDp)
        }
        val dpadRadius = dpadSize / 2f
        val preferredDpadCenterX = if (inwardOverlay) {
            SegaLayout.leftControlCenterXDp(columns.bezelWidthDp)
        } else {
            SegaLayout.bezelDpadCenterXDp(columns.bezelWidthDp, cutoutLeftDp)
        }
        val dpadCenterXDp = preferredDpadCenterX.coerceIn(
            minSafeX + dpadRadius,
            (maxSafeX - dpadRadius).coerceAtLeast(minSafeX + dpadRadius),
        )
        val maxDpadTop = (windowHeightDp - dpadSize - 8f).coerceAtLeast(0f)
        val dpadTop = (windowHeightDp * SegaLayout.THUMB_CENTER_FRACTION - dpadRadius)
            .coerceIn(0f, maxDpadTop)
        val dpadLeft = (dpadCenterXDp - dpadRadius).coerceAtLeast(0f)

        val modeW = 48f
        val modeH = 24f
        val modeTop = (dpadTop - 12f - modeH).coerceAtLeast(52f)
        val modeLeft = (dpadCenterXDp - modeW / 2f).coerceIn(
            minSafeX,
            (maxSafeX - modeW).coerceAtLeast(minSafeX),
        )
        HoldPill(
            label = "MODE",
            pressed = modeMask != 0,
            onPressedChange = { pressed -> onModeMaskChange(if (pressed) InputMapper.BTN_MODE else 0) },
            fontSize = 8.5.sp,
            modifier = Modifier
                .offset(x = modeLeft.dp, y = modeTop.dp)
                .size(width = modeW.dp, height = modeH.dp),
        )
        SegaDpad(
            mask = dpadMask,
            onMaskChange = onDpadMaskChange,
            modifier = Modifier
                .offset(x = dpadLeft.dp, y = dpadTop.dp)
                .size(dpadSize.dp),
        )

        if (showFaceControls) {
            val cluster = remember(sixButtonMode) {
                SegaLayout.faceCluster(threeButtonMode = !sixButtonMode)
            }
            val clusterSpanDp = if (inwardOverlay) columns.bezelWidthDp else rightAvailableDp
            val clusterScale = SegaLayout.faceClusterScale(cluster.widthDp, clusterSpanDp)
            val clusterW = cluster.widthDp * clusterScale
            val clusterH = cluster.heightDp * clusterScale
            val preferredClusterCenterX = if (inwardOverlay) {
                SegaLayout.rightControlCenterXDp(windowWidthDp, columns.bezelWidthDp)
            } else {
                SegaLayout.bezelFaceCenterXDp(windowWidthDp, columns.bezelWidthDp, cutoutRightDp)
            }
            val clusterCenterXDp = preferredClusterCenterX.coerceIn(
                minSafeX + clusterW / 2f,
                (maxSafeX - clusterW / 2f).coerceAtLeast(minSafeX + clusterW / 2f),
            )
            val clusterLeft = clusterCenterXDp - clusterW / 2f
            val clusterTop = (windowHeightDp * SegaLayout.THUMB_CENTER_FRACTION - clusterH / 2f)
                .coerceIn(0f, (windowHeightDp - clusterH - 6f).coerceAtLeast(0f))

            val startW = 58f
            val startH = 28f
            val startLeft = (clusterCenterXDp - startW / 2f).coerceIn(
                minSafeX,
                (maxSafeX - startW).coerceAtLeast(minSafeX),
            )
            val startTop = (clusterTop - 8f - startH).coerceAtLeast(48f)
            SegaStartButton(
                pressed = startMask != 0,
                onPressedChange = { pressed -> onStartMaskChange(if (pressed) InputMapper.BTN_START else 0) },
                modifier = Modifier
                    .offset(x = startLeft.dp, y = startTop.dp)
                    .size(width = startW.dp, height = startH.dp),
            )
            FaceClusterCanvas(
                cluster = cluster,
                scale = clusterScale,
                pressedMask = faceMask,
                onMaskChange = onFaceMaskChange,
                modifier = Modifier.offset(x = clusterLeft.dp, y = clusterTop.dp),
            )
        }
    }
}

@Composable
private fun SegaRightBezel(
    hudTitle: String,
    sixButtonMode: Boolean,
    inwardOverlay: Boolean,
    crtEnabled: Boolean,
    regionLabel: String,
    crc32Hex: String,
    statusMessage: String,
    menuOpen: Boolean,
    onToggleMenu: () -> Unit,
    onCloseMenu: () -> Unit,
    onOpenRom: () -> Unit,
    onQuickSave: () -> Unit,
    onQuickLoad: () -> Unit,
    onToggleCrt: () -> Unit,
    onToggleInwardOverlay: () -> Unit,
    onReset: () -> Unit,
    onToggleSixButtonMode: () -> Unit,
    modifier: Modifier = Modifier,
) {
    BoxWithConstraints(
        modifier = modifier.windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Right)),
    ) {
        // Top-right Menu pill (44x32 dp) tucked into the bezel corner.
        SegaMenuButton(
            label = if (menuOpen) "CLOSE" else "MENU",
            active = menuOpen,
            onClick = onToggleMenu,
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(top = 10.dp, end = 8.dp)
                .size(width = 44.dp, height = 32.dp),
        )

        if (menuOpen) {
            MenuPanel(
                hudTitle = hudTitle,
                sixButtonMode = sixButtonMode,
                inwardOverlay = inwardOverlay,
                crtEnabled = crtEnabled,
                regionLabel = regionLabel,
                crc32Hex = crc32Hex,
                statusMessage = statusMessage,
                onOpenRom = {
                    onCloseMenu()
                    onOpenRom()
                },
                onQuickSave = onQuickSave,
                onQuickLoad = onQuickLoad,
                onToggleCrt = onToggleCrt,
                onToggleInwardOverlay = onToggleInwardOverlay,
                onReset = onReset,
                onToggleSixButtonMode = onToggleSixButtonMode,
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(start = 8.dp, end = 8.dp, top = 48.dp, bottom = 8.dp)
                    .fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun MenuPanel(
    hudTitle: String,
    sixButtonMode: Boolean,
    inwardOverlay: Boolean,
    crtEnabled: Boolean,
    regionLabel: String,
    crc32Hex: String,
    statusMessage: String,
    onOpenRom: () -> Unit,
    onQuickSave: () -> Unit,
    onQuickLoad: () -> Unit,
    onToggleCrt: () -> Unit,
    onToggleInwardOverlay: () -> Unit,
    onReset: () -> Unit,
    onToggleSixButtonMode: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(12.dp))
            .background(Color(0xF2131A25))
            .border(1.dp, Color(0xFF2C3849), RoundedCornerShape(12.dp))
            .verticalScroll(rememberScrollState())
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Text(
            text = hudTitle.ifBlank { "GENESIS" }.uppercase(Locale.ROOT),
            color = Color(0xFFF8FAFC),
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.4.sp,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        val info = listOf(regionLabel.uppercase(Locale.ROOT), crc32Hex)
            .filter { it.isNotBlank() }
            .joinToString("  •  ")
        if (info.isNotBlank()) {
            Text(
                text = info,
                color = Color(0xFF7DD3FC),
                fontSize = 9.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.height(2.dp))
        MenuActionButton(label = "OPEN ROM (SAF)", onClick = onOpenRom, modifier = Modifier.fillMaxWidth())
        MenuActionButton(label = "SAVE STATE", onClick = onQuickSave, modifier = Modifier.fillMaxWidth())
        MenuActionButton(label = "LOAD STATE", onClick = onQuickLoad, modifier = Modifier.fillMaxWidth())
        MenuActionButton(
            label = if (crtEnabled) "CRT SCANLINES: ON" else "CRT SCANLINES: OFF",
            onClick = onToggleCrt,
            modifier = Modifier.fillMaxWidth(),
        )
        MenuActionButton(
            label = if (sixButtonMode) "PAD: 6-BUTTON" else "PAD: 3-BUTTON",
            onClick = onToggleSixButtonMode,
            highlighted = !sixButtonMode,
            modifier = Modifier.fillMaxWidth(),
        )
        MenuActionButton(
            label = if (inwardOverlay) "OVERLAY: INWARD" else "OVERLAY: BEZEL",
            onClick = onToggleInwardOverlay,
            highlighted = !inwardOverlay,
            modifier = Modifier.fillMaxWidth(),
        )
        MenuActionButton(label = "RESET (SOFT)", onClick = onReset, modifier = Modifier.fillMaxWidth())
        if (statusMessage.isNotBlank()) {
            Spacer(Modifier.height(2.dp))
            Text(
                text = statusMessage,
                color = Color(0xFF94A3B8),
                fontSize = 9.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun MenuActionButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    highlighted: Boolean = false,
) {
    Box(
        modifier = modifier
            .height(28.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(if (highlighted) Color(0xFF1B5E96) else Color(0xFF1D2633))
            .border(
                width = 1.dp,
                color = if (highlighted) Color(0xFF56B8F5) else Color(0xFF2E3949),
                shape = RoundedCornerShape(8.dp),
            )
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = Color(0xFFE2E8F0),
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.4.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

/** Toggle pill for the top-right MENU/CLOSE action with proper click semantics. */
@Composable
private fun SegaMenuButton(
    label: String,
    active: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val highlighted = active || pressed
    val shape = RoundedCornerShape(10.dp)
    Box(
        modifier = modifier
            .clip(shape)
            .background(if (highlighted) Color(0xFF2B8FE0) else Color(0xFF222A36))
            .border(1.dp, if (highlighted) Color(0xFF7DD3FC) else Color(0xFF344052), shape)
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = if (highlighted) Color.White else Color(0xFFD5DEEA),
            fontSize = 9.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.5.sp,
            maxLines = 1,
        )
    }
}

/** Momentary pill button with multi-touch-safe press/release tracking (MODE, START, MENU). */
@Composable
private fun HoldPill(
    label: String,
    pressed: Boolean,
    onPressedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    fontSize: TextUnit = 9.sp,
    shape: androidx.compose.ui.graphics.Shape = RoundedCornerShape(50),
) {
    val currentOnPressedChange by rememberUpdatedState(onPressedChange)
    val shapeColor = if (pressed) Color(0xFF2B8FE0) else Color(0xFF222A36)
    val borderColor = if (pressed) Color(0xFF7DD3FC) else Color(0xFF344052)
    Box(
        modifier = modifier
            .clip(shape)
            .background(shapeColor)
            .border(1.dp, borderColor, shape)
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    down.consume()
                    currentOnPressedChange(true)
                    try {
                        while (true) {
                            val event = awaitPointerEvent()
                            val change = event.changes.firstOrNull { it.id == down.id } ?: break
                            if (!change.pressed) {
                                change.consume()
                                break
                            }
                            change.consume()
                        }
                    } finally {
                        currentOnPressedChange(false)
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = if (pressed) Color.White else Color(0xFFD5DEEA),
            fontSize = fontSize,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.5.sp,
            maxLines = 1,
        )
    }
}

@Composable
private fun SegaStartButton(
    pressed: Boolean,
    onPressedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val currentOnPressedChange by rememberUpdatedState(onPressedChange)
    val textMeasurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val labelSize = with(density) { 8.5f.dp.toSp() }
    Canvas(
        modifier = modifier.pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                down.consume()
                currentOnPressedChange(true)
                try {
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) {
                            change.consume()
                            break
                        }
                        change.consume()
                    }
                } finally {
                    currentOnPressedChange(false)
                }
            }
        },
    ) {
        val w = size.width
        val h = size.height
        val strokeW = h * 0.74f
        val sweep = 44f
        val halfRad = Math.toRadians((sweep / 2f).toDouble())
        val chord = w * 0.62f
        val radius = (chord / (2.0 * sin(halfRad))).toFloat()
        val sag = radius * (1f - cos(halfRad).toFloat())
        val contentH = sag + strokeW
        val top = (h - contentH) / 2f
        val centerY = top + strokeW / 2f + radius
        val arcLeft = w / 2f - radius
        val arcTop = centerY - radius
        val arcSize = Size(radius * 2f, radius * 2f)
        val startAngle = 270f - sweep / 2f

        // Soft drop shadow
        drawArc(
            color = Color(0x66000000),
            startAngle = startAngle,
            sweepAngle = sweep,
            useCenter = false,
            topLeft = Offset(arcLeft, arcTop + 1.5.dp.toPx()),
            size = arcSize,
            style = Stroke(width = strokeW, cap = StrokeCap.Round),
        )
        // Outer recessed rim
        drawArc(
            color = Color(0xFF070A0F),
            startAngle = startAngle,
            sweepAngle = sweep,
            useCenter = false,
            topLeft = Offset(arcLeft, arcTop),
            size = arcSize,
            style = Stroke(width = strokeW, cap = StrokeCap.Round),
        )
        // Concave body
        val bodyInset = 1.6.dp.toPx()
        drawArc(
            brush = Brush.verticalGradient(
                colors = if (pressed) {
                    listOf(Color(0xFF63C9FB), Color(0xFF1B6FC0))
                } else {
                    listOf(Color(0xFF465264), Color(0xFF1A202B))
                },
                startY = top,
                endY = top + contentH,
            ),
            startAngle = startAngle,
            sweepAngle = sweep,
            useCenter = false,
            topLeft = Offset(arcLeft, arcTop),
            size = arcSize,
            style = Stroke(width = (strokeW - bodyInset * 2f).coerceAtLeast(1f), cap = StrokeCap.Round),
        )
        // Subtle recessed top gloss line
        drawArc(
            color = Color(if (pressed) 0x55FFFFFF else 0x24FFFFFF),
            startAngle = startAngle + 5f,
            sweepAngle = sweep - 10f,
            useCenter = false,
            topLeft = Offset(arcLeft, arcTop + bodyInset + 1.2.dp.toPx()),
            size = arcSize,
            style = Stroke(width = 1.dp.toPx(), cap = StrokeCap.Round),
        )

        val measured = textMeasurer.measure(
            text = AnnotatedString("START"),
            style = TextStyle(
                color = if (pressed) Color.White else Color(0xFFE8EEF6),
                fontSize = labelSize,
                fontWeight = FontWeight.ExtraBold,
                letterSpacing = 0.6.sp,
            ),
            maxLines = 1,
        )
        drawText(
            textLayoutResult = measured,
            topLeft = Offset(
                x = (w - measured.size.width) / 2f,
                y = (h - measured.size.height) / 2f + 0.5.dp.toPx(),
            ),
        )
    }
}

/** Authentic Sega 6-button (or 3-button) curved arc with one shared multi-touch hit region. */
@Composable
private fun FaceClusterCanvas(
    cluster: SegaLayout.FaceCluster,
    scale: Float,
    pressedMask: Int,
    onMaskChange: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val haptic = LocalHapticFeedback.current
    val currentOnMaskChange by rememberUpdatedState(onMaskChange)
    val textMeasurer = rememberTextMeasurer()
    val density = LocalDensity.current

    Canvas(
        modifier = modifier
            .size(width = (cluster.widthDp * scale).dp, height = (cluster.heightDp * scale).dp)
            .pointerInput(cluster, scale) {
                val active = mutableMapOf<PointerId, Int>()
                val pxPerDp = size.width / cluster.widthDp
                fun publishMask() {
                    val mask = active.values.fold(0) { acc, bit -> acc or bit }
                    currentOnMaskChange(mask)
                }
                try {
                    awaitPointerEventScope {
                        while (true) {
                            val event = awaitPointerEvent()
                            for (change in event.changes) {
                                if (change.pressed) {
                                    val hit = SegaLayout.hitTestFaceCluster(
                                        xDp = change.position.x / pxPerDp,
                                        yDp = change.position.y / pxPerDp,
                                        cluster = cluster,
                                    )
                                    val previous = active[change.id] ?: 0
                                    if (hit != previous) {
                                        if (hit != 0) {
                                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                        }
                                        active[change.id] = hit
                                        publishMask()
                                    }
                                    change.consume()
                                } else if (active.remove(change.id) != null) {
                                    change.consume()
                                    publishMask()
                                }
                            }
                        }
                    }
                } finally {
                    if (active.any { it.value != 0 }) {
                        currentOnMaskChange(0)
                    }
                    active.clear()
                }
            },
    ) {
        val k = size.width / cluster.widthDp
        for (btn in cluster.buttons) {
            val cx = btn.centerXDp * k
            val cy = btn.centerYDp * k
            val pressed = (pressedMask and btn.bit) != 0
            val baseR = btn.diameterDp * 0.5f * k
            val r = if (pressed) baseR * 0.93f else baseR

            // Drop shadow
            drawCircle(
                color = Color(0x66000000),
                radius = r,
                center = Offset(cx, cy + 2.dp.toPx()),
            )
            // Outer rim / bezel
            drawCircle(
                color = if (pressed) Color(0xFF1C5E96) else Color(0xFF3A4454),
                radius = r,
                center = Offset(cx, cy),
            )
            // Concave charcoal face (glowing cyan when pressed)
            drawCircle(
                brush = Brush.radialGradient(
                    colors = if (pressed) {
                        listOf(Color(0xFF74D2FF), Color(0xFF2B8FE0), Color(0xFF114B84))
                    } else {
                        listOf(Color(0xFF4E5A6C), Color(0xFF272F3B), Color(0xFF10151C))
                    },
                    center = Offset(cx - r * 0.30f, cy - r * 0.36f),
                    radius = r * 1.55f,
                ),
                radius = r * 0.92f,
                center = Offset(cx, cy),
            )
            // Inner concave dish shadow
            drawCircle(
                color = Color(0x59070A0F),
                radius = r * 0.92f,
                center = Offset(cx, cy),
                style = Stroke(width = (r * 0.10f).coerceAtLeast(1f)),
            )
            // Crisp rim highlight
            drawCircle(
                color = if (pressed) Color(0x66FFFFFF) else Color(0x30FFFFFF),
                radius = r * 0.965f,
                center = Offset(cx, cy),
                style = Stroke(width = 1.dp.toPx()),
            )

            // Crisp white legend
            val fontSize = with(density) { (btn.diameterDp * (if (pressed) 0.37f else 0.40f)).dp.toSp() }
            val measured = textMeasurer.measure(
                text = AnnotatedString(btn.label),
                style = TextStyle(
                    color = Color.White,
                    fontSize = fontSize,
                    fontWeight = FontWeight.ExtraBold,
                ),
                maxLines = 1,
            )
            drawText(
                textLayoutResult = measured,
                topLeft = Offset(
                    x = cx - measured.size.width / 2f,
                    y = cy - measured.size.height / 2f + 0.5.dp.toPx(),
                ),
            )
        }
    }
}

/** Sega circular 8-way floating-disc D-pad drawn procedurally (no text label). */
@Composable
private fun SegaDpad(
    mask: Int,
    onMaskChange: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val haptic = LocalHapticFeedback.current
    val currentOnMaskChange by rememberUpdatedState(onMaskChange)

    Canvas(
        modifier = modifier.pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                down.consume()
                var lastMask = 0
                fun applyPosition(position: Offset) {
                    val half = size.width / 2f
                    if (half <= 0f) return
                    val next = SegaLayout.dpadTouchMask(
                        nx = (position.x - half) / half,
                        ny = (position.y - half) / half,
                    )
                    if (next != lastMask) {
                        lastMask = next
                        if (next != 0) {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        }
                        currentOnMaskChange(next)
                    }
                }
                applyPosition(down.position)
                try {
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) {
                            change.consume()
                            break
                        }
                        change.consume()
                        applyPosition(change.position)
                    }
                } finally {
                    if (lastMask != 0) {
                        currentOnMaskChange(0)
                    }
                }
            }
        },
    ) {
        val cx = size.width / 2f
        val cy = size.height / 2f
        val r = size.minDimension * 0.5f - 1.dp.toPx()
        val up = (mask and InputMapper.BTN_UP) != 0
        val down = (mask and InputMapper.BTN_DOWN) != 0
        val left = (mask and InputMapper.BTN_LEFT) != 0
        val right = (mask and InputMapper.BTN_RIGHT) != 0
        val anyActive = mask != 0

        // Ambient shadow
        drawCircle(
            color = Color(0x73000000),
            radius = r,
            center = Offset(cx, cy + 2.5.dp.toPx()),
        )
        // Dark concave outer dish
        drawCircle(
            brush = Brush.radialGradient(
                colors = listOf(Color(0xFF2C3441), Color(0xFF171C25), Color(0xFF090C11)),
                center = Offset(cx - r * 0.24f, cy - r * 0.30f),
                radius = r * 1.45f,
            ),
            radius = r,
            center = Offset(cx, cy),
        )
        // Concave inner rim darkening
        drawCircle(
            brush = Brush.radialGradient(
                colors = listOf(Color.Transparent, Color.Transparent, Color(0xB3000000)),
                center = Offset(cx, cy),
                radius = r,
            ),
            radius = r,
            center = Offset(cx, cy),
        )
        // Outer rim bevel
        drawCircle(
            color = Color(0x55000000),
            radius = r,
            center = Offset(cx, cy),
            style = Stroke(width = 1.8.dp.toPx()),
        )
        drawCircle(
            color = Color(if (anyActive) 0x5538BDF8 else 0x33FFFFFF),
            radius = r - 0.9.dp.toPx(),
            center = Offset(cx, cy),
            style = Stroke(width = 1.dp.toPx()),
        )

        // Subtle diagonal ridges at 45/135/225/315 degrees (SE/SW/NW/NE on screen)
        val ridgeAngles = floatArrayOf(45f, 135f, 225f, 315f)
        val ridgeActive = booleanArrayOf(
            down && right,
            down && left,
            up && left,
            up && right,
        )
        for (i in ridgeAngles.indices) {
            val rad = Math.toRadians(ridgeAngles[i].toDouble())
            val cosA = cos(rad).toFloat()
            val sinA = sin(rad).toFloat()
            val p1 = Offset(cx + cosA * r * 0.41f, cy + sinA * r * 0.41f)
            val p2 = Offset(cx + cosA * r * 0.74f, cy + sinA * r * 0.74f)
            val ridgeW = r * 0.15f
            drawLine(
                color = Color(0x77000000),
                start = Offset(p1.x, p1.y + 1.5.dp.toPx()),
                end = Offset(p2.x, p2.y + 1.5.dp.toPx()),
                strokeWidth = ridgeW,
                cap = StrokeCap.Round,
            )
            drawLine(
                color = if (ridgeActive[i]) Color(0xFF4FC3F7) else Color(0xFF39434F),
                start = p1,
                end = p2,
                strokeWidth = ridgeW,
                cap = StrokeCap.Round,
            )
            drawLine(
                color = if (ridgeActive[i]) Color(0x88FFFFFF) else Color(0x2EFFFFFF),
                start = Offset(p1.x, p1.y - 1.2.dp.toPx()),
                end = Offset(p2.x, p2.y - 1.2.dp.toPx()),
                strokeWidth = ridgeW * 0.42f,
                cap = StrokeCap.Round,
            )
        }

        // Raised directional cross
        val armLen = r * 0.84f
        val armHalfW = r * 0.215f
        val corner = CornerRadius(r * 0.10f, r * 0.10f)
        val shadowOff = 1.8.dp.toPx()
        val vLeft = cx - armHalfW
        val vTop = cy - armLen
        val vSize = Size(armHalfW * 2f, armLen * 2f)
        val hLeft = cx - armLen
        val hTop = cy - armHalfW
        val hSize = Size(armLen * 2f, armHalfW * 2f)

        drawRoundRect(
            color = Color(0x80000000),
            topLeft = Offset(vLeft + shadowOff * 0.5f, vTop + shadowOff),
            size = vSize,
            cornerRadius = corner,
        )
        drawRoundRect(
            color = Color(0x80000000),
            topLeft = Offset(hLeft + shadowOff * 0.5f, hTop + shadowOff),
            size = hSize,
            cornerRadius = corner,
        )
        val crossBrush = Brush.linearGradient(
            colors = listOf(Color(0xFF536076), Color(0xFF2B3341)),
            start = Offset(cx - armLen, cy - armLen),
            end = Offset(cx + armLen, cy + armLen),
        )
        drawRoundRect(brush = crossBrush, topLeft = Offset(vLeft, vTop), size = vSize, cornerRadius = corner)
        drawRoundRect(brush = crossBrush, topLeft = Offset(hLeft, hTop), size = hSize, cornerRadius = corner)
        drawRoundRect(
            color = Color(0x30FFFFFF),
            topLeft = Offset(vLeft, vTop),
            size = vSize,
            cornerRadius = corner,
            style = Stroke(width = 1.dp.toPx()),
        )
        drawRoundRect(
            color = Color(0x30FFFFFF),
            topLeft = Offset(hLeft, hTop),
            size = hSize,
            cornerRadius = corner,
            style = Stroke(width = 1.dp.toPx()),
        )

        // Active directional glow on each engaged arm
        val inset = 2.dp.toPx()
        val glow = Brush.linearGradient(
            colors = listOf(Color(0xF238BDF8), Color(0xD91D6FD1)),
            start = Offset(cx - armLen, cy - armLen),
            end = Offset(cx + armLen, cy + armLen),
        )
        if (up) {
            drawRoundRect(
                brush = glow,
                topLeft = Offset(vLeft + inset, vTop + inset),
                size = Size(armHalfW * 2f - inset * 2f, armLen - inset),
                cornerRadius = CornerRadius(r * 0.07f, r * 0.07f),
            )
        }
        if (down) {
            drawRoundRect(
                brush = glow,
                topLeft = Offset(vLeft + inset, cy),
                size = Size(armHalfW * 2f - inset * 2f, armLen - inset),
                cornerRadius = CornerRadius(r * 0.07f, r * 0.07f),
            )
        }
        if (left) {
            drawRoundRect(
                brush = glow,
                topLeft = Offset(hLeft + inset, hTop + inset),
                size = Size(armLen - inset, armHalfW * 2f - inset * 2f),
                cornerRadius = CornerRadius(r * 0.07f, r * 0.07f),
            )
        }
        if (right) {
            drawRoundRect(
                brush = glow,
                topLeft = Offset(cx, hTop + inset),
                size = Size(armLen - inset, armHalfW * 2f - inset * 2f),
                cornerRadius = CornerRadius(r * 0.07f, r * 0.07f),
            )
        }

        // Center pivot dimple
        val pivotR = r * 0.17f
        drawCircle(
            color = Color(0xFF0E1219),
            radius = pivotR,
            center = Offset(cx, cy + 0.6.dp.toPx()),
        )
        drawCircle(
            color = Color(0x3DFFFFFF),
            radius = pivotR,
            center = Offset(cx, cy + 0.6.dp.toPx()),
            style = Stroke(width = 1.dp.toPx()),
        )
        if (anyActive) {
            drawCircle(
                color = Color(0x6638BDF8),
                radius = pivotR * 0.55f,
                center = Offset(cx, cy + 0.6.dp.toPx()),
            )
        }
    }
}
