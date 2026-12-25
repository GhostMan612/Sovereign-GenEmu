package com.sovereign.genemu

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.opengl.GLES30
import android.opengl.GLSurfaceView
import android.util.Log
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import java.util.Locale
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

/**
 * Dedicated GLES 3.0 `GL_NEAREST` nearest-neighbor renderer + low-latency `AudioTrack` worker loop.
 */
class EmulatorEngine(
    private val filesDir: File,
    private val onPerfUpdate: (fps: Double, crc32: Int) -> Unit,
) {
    private val native = NativeEmulator(NativeEmulator.DEFAULT_SAMPLE_RATE_HZ)
    private val frameLock = Any()
    private var workerBuf: ByteBuffer = ByteBuffer.allocateDirect(320 * 240 * 4).order(ByteOrder.nativeOrder())
    private var sharedBuf: ByteBuffer = ByteBuffer.allocateDirect(320 * 240 * 4).order(ByteOrder.nativeOrder())
    private var renderBuf: ByteBuffer = ByteBuffer.allocateDirect(320 * 240 * 4).order(ByteOrder.nativeOrder())
    private var sharedWidth = 320
    private var sharedHeight = 224
    private var hasNewFrame = false
    private val audioScratch = ShortArray(4096)

    @Volatile private var currentRomCrc = "demo"
    @Volatile private var isPalRegion = false
    @Volatile private var romLoaded = false
    @Volatile private var running = false
    @Volatile private var touchMask = 0
    @Volatile private var gamepadMask = 0
    @Volatile var crtScanlinesEnabled = false

    private var workerThread: Thread? = null
    private var glView: GLSurfaceView? = null
    @Volatile private var audioTrack: AudioTrack? = null

    fun attachGlView(view: GLSurfaceView) {
        glView = view
    }

    fun loadRom(bytes: ByteArray): NativeEmulator.RomSummary? {
        val wasRunning = running
        pause()
        val summary = if (bytes.isEmpty()) native.loadCleanRoomDemo() else native.loadRom(bytes)
        if (summary != null) {
            currentRomCrc = sanitizeCrcFilename(summary.crc32Hex)
            isPalRegion = summary.region.equals("Pal", ignoreCase = true)
            romLoaded = true
            val sram = AtomicStorage.readOrNull(sramFile())
            if (sram != null) native.loadSram(sram)
            if (wasRunning || bytes.isEmpty()) resume()
        }
        return summary
    }

    fun setTouchButtons(mask: Int) {
        touchMask = mask and 0x0FFF
        native.setInput(0, touchMask or gamepadMask)
    }

    fun setGamepadButtons(mask: Int) {
        gamepadMask = mask and 0x0FFF
        native.setInput(0, touchMask or gamepadMask)
    }

    fun setSixButtonPad(sixButton: Boolean) {
        native.setPadType(0, sixButton)
    }

    fun resetSoft() = native.reset(false)

    fun quickSave(): Boolean {
        if (!romLoaded) return false
        val bytes = native.saveState() ?: return false
        return runCatching {
            AtomicStorage.writeAtomic(stateFile(), bytes)
            true
        }.getOrDefault(false)
    }

    fun quickLoad(): Boolean {
        if (!romLoaded) return false
        val bytes = AtomicStorage.readOrNull(stateFile()) ?: return false
        return native.loadState(bytes)
    }

    fun resume() {
        if (!romLoaded || running) return
        running = true
        glView?.onResume()
        startAudioTrack()
        workerThread = Thread(::runLoop, "GenEmuWorker").apply { start() }
    }

    fun pause() {
        running = false
        val worker = workerThread
        workerThread = null
        worker?.let { t ->
            runCatching { t.join(2000) }
        }
        glView?.onPause()
        stopAudioTrack()
        flushDirtySram()
    }

    fun destroy() {
        pause()
        native.close()
    }

    private fun sanitizeCrcFilename(raw: String): String {
        val clean = raw.trim()
        return if (Regex("^0x[0-9A-Fa-f]{8}$").matches(clean)) clean else "demo"
    }

    private fun sramFile(): File = File(filesDir, "sram_$currentRomCrc.srm")
    private fun stateFile(): File = File(filesDir, "slot0_$currentRomCrc.sgen")

    private fun flushDirtySram() {
        val dirty = native.takeDirtySram() ?: return
        runCatching { AtomicStorage.writeAtomic(sramFile(), dirty) }
    }

    private fun startAudioTrack() {
        stopAudioTrack()
        audioTrack = runCatching {
            val minBuf = AudioTrack.getMinBufferSize(
                NativeEmulator.DEFAULT_SAMPLE_RATE_HZ,
                AudioFormat.CHANNEL_OUT_STEREO,
                AudioFormat.ENCODING_PCM_16BIT,
            ).coerceAtLeast(4096)
            AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_GAME)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build()
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setSampleRate(NativeEmulator.DEFAULT_SAMPLE_RATE_HZ)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                        .build()
                )
                .setBufferSizeInBytes(minBuf * 2)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .build().also { it.play() }
        }.getOrNull()
    }

    private fun stopAudioTrack() {
        audioTrack?.let { track ->
            runCatching {
                track.pause()
                track.flush()
                track.release()
            }
        }
        audioTrack = null
    }

    private fun runLoop() {
        val framePeriodNs = if (isPalRegion) 20_000_000L else 16_688_155L // 50 Hz PAL / 59.9227 Hz NTSC
        var nextFrameDeadline = System.nanoTime()
        var windowStartNs = nextFrameDeadline
        var windowFrames = 0
        var totalFrames = 0L
        var lastSentMask = -1

        while (running) {
            val mask = touchMask or gamepadMask
            if (mask != lastSentMask) {
                native.setInput(0, mask)
                lastSentMask = mask
            }

            workerBuf.rewind()
            val shouldLog = (windowFrames + 1) >= 60
            val res = native.stepFrame(workerBuf, audioScratch, computeCrc = shouldLog)

            // Triple-buffer swap: lock held only for reference swap (< 1 us), never during GL upload.
            synchronized(frameLock) {
                val tmp = sharedBuf
                sharedBuf = workerBuf
                workerBuf = tmp
                sharedWidth = res.width
                sharedHeight = res.height
                hasNewFrame = true
            }

            if (res.drainedSamples > 0) {
                audioTrack?.let { track ->
                    runCatching {
                        track.write(audioScratch, 0, res.drainedSamples, AudioTrack.WRITE_NON_BLOCKING)
                    }
                }
            }

            totalFrames++
            windowFrames++
            val now = System.nanoTime()
            if (shouldLog) {
                val elapsedSec = (now - windowStartNs) / 1_000_000_000.0
                val fps = if (elapsedSec > 0.0) windowFrames / elapsedSec else 60.0
                Log.i(
                    "GenEmuPerf",
                    String.format(
                        Locale.ROOT,
                        "fps=%.1f frames=%d size=%dx%d crc32=0x%08X",
                        fps,
                        totalFrames,
                        res.width,
                        res.height,
                        res.crc32,
                    ),
                )
                onPerfUpdate(fps, res.crc32)
                windowFrames = 0
                windowStartNs = now
            }

            nextFrameDeadline += framePeriodNs
            val sleepNs = nextFrameDeadline - System.nanoTime()
            if (sleepNs > 1_000_000L) {
                runCatching { Thread.sleep(sleepNs / 1_000_000L, (sleepNs % 1_000_000L).toInt()) }
            } else if (sleepNs < -framePeriodNs * 4) {
                nextFrameDeadline = System.nanoTime()
            }
        }
    }

    fun renderLatestFrame(upload: (buf: ByteBuffer, width: Int, height: Int, crt: Boolean, dirty: Boolean) -> Unit) {
        val w: Int
        val h: Int
        val dirty: Boolean
        synchronized(frameLock) {
            if (hasNewFrame) {
                val tmp = renderBuf
                renderBuf = sharedBuf
                sharedBuf = tmp
                hasNewFrame = false
                dirty = true
            } else {
                dirty = false
            }
            w = sharedWidth
            h = sharedHeight
        }
        renderBuf.position(0)
        upload(renderBuf, w, h, crtScanlinesEnabled, dirty)
    }
}

class GlesFrameRenderer(
    private val engine: EmulatorEngine,
    private val fragmentShaderSource: String = FRAGMENT_SHADER_FALLBACK,
) : GLSurfaceView.Renderer {
    private var program = 0
    private var textureId = 0
    private var surfaceW = 320
    private var surfaceH = 224
    private var texW = 0
    private var texH = 0
    private var uScanlinesLoc = -1
    private var uActiveHeightLoc = -1
    private var aPosLoc = -1
    private var aUvLoc = -1

    private val quadVerts: FloatBuffer = ByteBuffer.allocateDirect(16 * 4)
        .order(ByteOrder.nativeOrder())
        .asFloatBuffer()
        .apply {
            // X, Y, U, V (flipped V so row 0 is top of screen)
            put(
                floatArrayOf(
                    -1f, -1f, 0f, 1f,
                     1f, -1f, 1f, 1f,
                    -1f,  1f, 0f, 0f,
                     1f,  1f, 1f, 0f,
                )
            )
            position(0)
        }

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        GLES30.glClearColor(0.03f, 0.04f, 0.06f, 1.0f)
        val vs = compileShader(GLES30.GL_VERTEX_SHADER, VERTEX_SHADER)
        val fs = compileShader(GLES30.GL_FRAGMENT_SHADER, fragmentShaderSource)
        program = GLES30.glCreateProgram()
        GLES30.glAttachShader(program, vs)
        GLES30.glAttachShader(program, fs)
        GLES30.glLinkProgram(program)
        GLES30.glDeleteShader(vs)
        GLES30.glDeleteShader(fs)
        uScanlinesLoc = GLES30.glGetUniformLocation(program, "uScanlines")
        uActiveHeightLoc = GLES30.glGetUniformLocation(program, "uActiveHeight")
        aPosLoc = GLES30.glGetAttribLocation(program, "aPos")
        aUvLoc = GLES30.glGetAttribLocation(program, "aUv")
        texW = 0
        texH = 0

        val ids = IntArray(1)
        GLES30.glGenTextures(1, ids, 0)
        textureId = ids[0]
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, textureId)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MIN_FILTER, GLES30.GL_NEAREST)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MAG_FILTER, GLES30.GL_NEAREST)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_WRAP_S, GLES30.GL_CLAMP_TO_EDGE)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_WRAP_T, GLES30.GL_CLAMP_TO_EDGE)
    }

    override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
        surfaceW = width
        surfaceH = height
    }

    override fun onDrawFrame(gl: GL10?) {
        GLES30.glViewport(0, 0, surfaceW, surfaceH)
        GLES30.glClear(GLES30.GL_COLOR_BUFFER_BIT)

        val vp = InputMapper.compute4x3Viewport(surfaceW, surfaceH)
        GLES30.glViewport(vp.x, vp.y, vp.width, vp.height)
        GLES30.glUseProgram(program)
        GLES30.glActiveTexture(GLES30.GL_TEXTURE0)
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, textureId)

        engine.renderLatestFrame { buf, w, h, crt, dirty ->
            if (w != texW || h != texH) {
                texW = w
                texH = h
                GLES30.glTexImage2D(
                    GLES30.GL_TEXTURE_2D,
                    0,
                    GLES30.GL_RGBA,
                    w,
                    h,
                    0,
                    GLES30.GL_RGBA,
                    GLES30.GL_UNSIGNED_BYTE,
                    buf,
                )
            } else if (dirty) {
                GLES30.glTexSubImage2D(
                    GLES30.GL_TEXTURE_2D,
                    0,
                    0,
                    0,
                    w,
                    h,
                    GLES30.GL_RGBA,
                    GLES30.GL_UNSIGNED_BYTE,
                    buf,
                )
            }
            GLES30.glUniform1f(uScanlinesLoc, if (crt) 1.0f else 0.0f)
            if (uActiveHeightLoc >= 0) {
                GLES30.glUniform1f(uActiveHeightLoc, h.toFloat())
            }
        }

        quadVerts.position(0)
        GLES30.glEnableVertexAttribArray(aPosLoc)
        GLES30.glVertexAttribPointer(aPosLoc, 2, GLES30.GL_FLOAT, false, 16, quadVerts)
        quadVerts.position(2)
        GLES30.glEnableVertexAttribArray(aUvLoc)
        GLES30.glVertexAttribPointer(aUvLoc, 2, GLES30.GL_FLOAT, false, 16, quadVerts)
        GLES30.glDrawArrays(GLES30.GL_TRIANGLE_STRIP, 0, 4)
        GLES30.glDisableVertexAttribArray(aPosLoc)
        GLES30.glDisableVertexAttribArray(aUvLoc)
    }

    private fun compileShader(type: Int, src: String): Int {
        val shader = GLES30.glCreateShader(type)
        GLES30.glShaderSource(shader, src)
        GLES30.glCompileShader(shader)
        return shader
    }

    companion object {
        private const val VERTEX_SHADER = """#version 300 es
            in vec2 aPos;
            in vec2 aUv;
            out vec2 vUv;
            void main() {
                vUv = aUv;
                gl_Position = vec4(aPos, 0.0, 1.0);
            }
        """

        private const val FRAGMENT_SHADER_FALLBACK = """#version 300 es
            precision mediump float;
            uniform sampler2D uTex;
            uniform float uScanlines;
            uniform float uActiveHeight;
            in vec2 vUv;
            out vec4 fragColor;
            void main() {
                vec4 c = texture(uTex, vUv);
                if (uScanlines > 0.5) {
                    float rows = max(uActiveHeight, 224.0);
                    float line = sin(vUv.y * rows * 3.14159265);
                    float dim = mix(0.88, 1.0, line * line);
                    c.rgb *= dim;
                }
                fragColor = c;
            }
        """
    }
}

fun createEmulatorGlView(context: Context, engine: EmulatorEngine): GLSurfaceView {
    // Load clean-room master shader from manifests/assets_manifest.json with inline fallback.
    val shaderSrc = runCatching {
        context.assets.open("shaders/crt_subtle.glsl").bufferedReader().use { it.readText() }
    }.getOrNull()
    return GLSurfaceView(context).apply {
        setEGLContextClientVersion(3)
        setRenderer(
            if (shaderSrc != null) GlesFrameRenderer(engine, shaderSrc) else GlesFrameRenderer(engine)
        )
        renderMode = GLSurfaceView.RENDERMODE_CONTINUOUSLY
        engine.attachGlView(this)
    }
}
