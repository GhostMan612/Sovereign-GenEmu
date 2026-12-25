package com.sovereign.genemu

import android.view.KeyEvent
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class GenEmuAndroidUnitTest {
    @Test
    fun keyCodeMapperCoversGenesis6ButtonLayout() {
        assertEquals(InputMapper.BTN_UP, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_DPAD_UP))
        assertEquals(InputMapper.BTN_A, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_X))
        assertEquals(InputMapper.BTN_B, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_A))
        assertEquals(InputMapper.BTN_C, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_B))
        assertEquals(InputMapper.BTN_X, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_L1))
        assertEquals(InputMapper.BTN_Y, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_Y))
        assertEquals(InputMapper.BTN_Z, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_R1))
        assertEquals(InputMapper.BTN_START, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_START))
        assertEquals(InputMapper.BTN_MODE, InputMapper.keyCodeToGenesisMask(KeyEvent.KEYCODE_BUTTON_SELECT))
    }

    @Test
    fun dpadTouchMaps8DirectionsAndDeadzone() {
        assertEquals(0, InputMapper.dpadTouchToMask(0.05f, -0.05f))
        assertEquals(InputMapper.BTN_UP or InputMapper.BTN_RIGHT, InputMapper.dpadTouchToMask(0.8f, -0.7f))
        assertEquals(InputMapper.BTN_DOWN or InputMapper.BTN_LEFT, InputMapper.dpadTouchToMask(-0.9f, 0.9f))
    }

    @Test
    fun viewportPreserves4x3OnMotoG2025PortraitAndLandscape() {
        // Moto G (2025) portrait: 720x1604 -> 720x540 centered vertically
        val portrait = InputMapper.compute4x3Viewport(720, 1604)
        assertEquals(0, portrait.x)
        assertEquals(720, portrait.width)
        assertEquals(540, portrait.height)

        // Moto G (2025) landscape: 1604x720 -> 960x720 centered horizontally
        val landscape = InputMapper.compute4x3Viewport(1604, 720)
        assertEquals(0, landscape.y)
        assertEquals(960, landscape.width)
        assertEquals(720, landscape.height)
    }

    @Test
    fun atomicStorageWritesAndReplacesCleanly() {
        val dir = File(System.getProperty("java.io.tmpdir"), "genemu_android_test_${System.nanoTime()}")
        dir.mkdirs()
        try {
            val target = File(dir, "test.srm")
            val payload1 = byteArrayOf(1, 2, 3, 4)
            val payload2 = byteArrayOf(9, 8, 7, 6, 5)
            AtomicStorage.writeAtomic(target, payload1)
            assertArrayEquals(payload1, AtomicStorage.readOrNull(target))

            AtomicStorage.writeAtomic(target, payload2)
            assertArrayEquals(payload2, AtomicStorage.readOrNull(target))
            assertTrue(!File(dir, "test.srm.tmp").exists())
        } finally {
            dir.deleteRecursively()
        }
    }
}
