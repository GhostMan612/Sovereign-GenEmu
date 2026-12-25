package com.sovereign.genemu

import java.nio.ByteBuffer

/**
 * Thread-safe JNI lifecycle wrapper around the Rust `genemu-android-jni` cdylib.
 */
class NativeEmulator(sampleRateHz: Int = DEFAULT_SAMPLE_RATE_HZ) : AutoCloseable {
    private val lock = Any()
    @Volatile
    private var handle: Long = nativeCreate(sampleRateHz)

    fun loadRom(romBytes: ByteArray): RomSummary? = synchronized(lock) {
        if (handle == 0L) return null
        val raw = nativeLoadRom(handle, romBytes) ?: return null
        val parts = raw.split('|')
        if (parts.size < 3) return null
        val safeCrc = parts[2].trim().takeIf { CRC_HEX_PATTERN.matches(it) } ?: "0x00000000"
        RomSummary(title = parts[0], region = parts[1], crc32Hex = safeCrc)
    }

    fun loadCleanRoomDemo(): RomSummary? = loadRom(ByteArray(0))

    fun reset(hard: Boolean) = synchronized(lock) {
        if (handle != 0L) nativeReset(handle, hard)
    }

    fun setInput(port: Int, buttons: Int) = synchronized(lock) {
        if (handle != 0L) nativeSetInput(handle, port, buttons)
    }

    fun setPadType(port: Int, sixButton: Boolean) = synchronized(lock) {
        if (handle != 0L) nativeSetPadType(handle, port, sixButton)
    }

    fun stepFrame(
        rgbaDirectBuf: ByteBuffer,
        audioOut: ShortArray,
        computeCrc: Boolean = false,
    ): FrameResult = synchronized(lock) {
        if (handle == 0L) return FrameResult(320, 224, 0, 0)
        val drained = nativeStepFrame(handle, rgbaDirectBuf, audioOut)
        FrameResult(
            width = nativeActiveWidth(handle),
            height = nativeActiveHeight(handle),
            drainedSamples = drained,
            crc32 = if (computeCrc) nativeFramebufferCrc32(handle) else 0,
        )
    }

    fun saveState(): ByteArray? = synchronized(lock) {
        if (handle == 0L) null else nativeSaveState(handle)
    }

    fun loadState(bytes: ByteArray): Boolean = synchronized(lock) {
        if (handle == 0L) false else nativeLoadState(handle, bytes)
    }

    fun loadSram(bytes: ByteArray) = synchronized(lock) {
        if (handle != 0L) nativeLoadSram(handle, bytes)
    }

    fun takeDirtySram(): ByteArray? = synchronized(lock) {
        if (handle == 0L) null else nativeTakeDirtySram(handle)
    }

    override fun close() = synchronized(lock) {
        if (handle != 0L) {
            nativeDestroy(handle)
            handle = 0L
        }
    }

    data class RomSummary(val title: String, val region: String, val crc32Hex: String)
    data class FrameResult(val width: Int, val height: Int, val drainedSamples: Int, val crc32: Int)

    companion object {
        const val DEFAULT_SAMPLE_RATE_HZ = 44_100
        const val MAX_FRAME_WIDTH = 320
        const val MAX_FRAME_HEIGHT = 240
        private val CRC_HEX_PATTERN = Regex("^0x[0-9A-Fa-f]{8}$")

        init {
            System.loadLibrary("genemu_android_jni")
        }

        @JvmStatic private external fun nativeCreate(sampleRate: Int): Long
        @JvmStatic private external fun nativeDestroy(handle: Long)
        @JvmStatic private external fun nativeLoadRom(handle: Long, romBytes: ByteArray): String?
        @JvmStatic private external fun nativeReset(handle: Long, hard: Boolean)
        @JvmStatic private external fun nativeSetInput(handle: Long, port: Int, buttons: Int)
        @JvmStatic private external fun nativeSetPadType(handle: Long, port: Int, sixButton: Boolean)
        @JvmStatic private external fun nativeStepFrame(handle: Long, rgbaDirectBuf: ByteBuffer, audioOut: ShortArray): Int
        @JvmStatic private external fun nativeActiveWidth(handle: Long): Int
        @JvmStatic private external fun nativeActiveHeight(handle: Long): Int
        @JvmStatic private external fun nativeFramebufferCrc32(handle: Long): Int
        @JvmStatic private external fun nativeSaveState(handle: Long): ByteArray?
        @JvmStatic private external fun nativeLoadState(handle: Long, data: ByteArray): Boolean
        @JvmStatic private external fun nativeLoadSram(handle: Long, data: ByteArray)
        @JvmStatic private external fun nativeTakeDirtySram(handle: Long): ByteArray?
    }
}
