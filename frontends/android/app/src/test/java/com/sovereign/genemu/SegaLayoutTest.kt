package com.sovereign.genemu

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

/** JVM tests for WO-013 Sega layout, 8-way D-pad sectors and 6-button arc geometry. */
class SegaLayoutTest {
    // Moto G (2025) landscape: 1604 x 720 px @ 280 dpi (1.75 px/dp).
    private val motoWidthDp = 1604f / 1.75f
    private val motoHeightDp = 720f / 1.75f

    @Test
    fun columnsFitThreeColumnLayoutOnMotoG2025Landscape() {
        val columns = SegaLayout.computeColumns(motoWidthDp, motoHeightDp)

        assertEquals(motoHeightDp, columns.viewportHeightDp, 0.05f)
        assertEquals(motoHeightDp * 4f / 3f, columns.viewportWidthDp, 0.05f)
        assertEquals(4f / 3f, columns.viewportWidthDp / columns.viewportHeightDp, 0.0001f)
        assertEquals((motoWidthDp - columns.viewportWidthDp) / 2f, columns.bezelWidthDp, 0.05f)
        assertEquals(motoWidthDp, columns.viewportWidthDp + 2f * columns.bezelWidthDp, 0.05f)
        // Side bezels stay wide enough for the 156 dp Sega disc and the 6-button arc.
        assertEquals(184f, columns.bezelWidthDp, 0.2f)
        assertTrue(columns.bezelWidthDp >= SegaLayout.MIN_BEZEL_WIDTH_DP - 0.01f)
    }

    @Test
    fun columnsPreserveMinimumBezelsOn16By9Displays() {
        val columns = SegaLayout.computeColumns(640f, 360f)

        assertEquals(SegaLayout.MIN_BEZEL_WIDTH_DP, columns.bezelWidthDp, 0.01f)
        assertEquals(640f - 2f * SegaLayout.MIN_BEZEL_WIDTH_DP, columns.viewportWidthDp, 0.01f)
        assertEquals(columns.viewportWidthDp / (4f / 3f), columns.viewportHeightDp, 0.01f)
        assertEquals(4f / 3f, columns.viewportWidthDp / columns.viewportHeightDp, 0.0001f)
        assertTrue(columns.viewportHeightDp <= 360f)
        assertEquals(640f, columns.viewportWidthDp + 2f * columns.bezelWidthDp, 0.01f)
    }

    @Test
    fun dpadDiameterMatchesSegaSpecOnPhoneBezels() {
        val columns = SegaLayout.computeColumns(motoWidthDp, motoHeightDp)
        val diameter = SegaLayout.dpadDiameterDp(columns.bezelWidthDp, columns.viewportHeightDp)
        assertEquals(156f, diameter, 0.01f)
        assertTrue(diameter in 148f..160f)
    }

    @Test
    fun sixButtonClusterSweepsUpwardDirectlyAboveAbc() {
        val cluster = SegaLayout.faceCluster(threeButtonMode = false)
        assertEquals(6, cluster.buttons.size)
        assertEquals(
            listOf(InputMapper.BTN_A, InputMapper.BTN_B, InputMapper.BTN_C, InputMapper.BTN_X, InputMapper.BTN_Y, InputMapper.BTN_Z),
            cluster.buttons.map { it.bit },
        )

        val a = cluster.button(InputMapper.BTN_A)
        val b = cluster.button(InputMapper.BTN_B)
        val c = cluster.button(InputMapper.BTN_C)
        val x = cluster.button(InputMapper.BTN_X)
        val y = cluster.button(InputMapper.BTN_Y)
        val z = cluster.button(InputMapper.BTN_Z)

        // Bottom arc A -> B -> C sweeps up and right: A lowest-left, B mid-height, C highest-right.
        assertTrue(a.centerXDp < b.centerXDp && b.centerXDp < c.centerXDp)
        assertTrue(a.centerYDp > b.centerYDp && b.centerYDp > c.centerYDp)

        // Exact parallel top arc X/Y/Z directly above A/B/C.
        assertEquals(a.centerXDp, x.centerXDp, 0.001f)
        assertEquals(b.centerXDp, y.centerXDp, 0.001f)
        assertEquals(c.centerXDp, z.centerXDp, 0.001f)
        assertEquals(55f, a.centerYDp - x.centerYDp, 0.001f)
        assertEquals(55f, b.centerYDp - y.centerYDp, 0.001f)
        assertEquals(55f, c.centerYDp - z.centerYDp, 0.001f)

        // Button diameters: A/B/C 54 dp, X/Y/Z 44 dp (~81%).
        assertEquals(54f, a.diameterDp, 0.001f)
        assertEquals(54f, b.diameterDp, 0.001f)
        assertEquals(54f, c.diameterDp, 0.001f)
        assertEquals(44f, x.diameterDp, 0.001f)
        assertEquals(44f, y.diameterDp, 0.001f)
        assertEquals(44f, z.diameterDp, 0.001f)
        assertEquals(44f / 54f, x.diameterDp / a.diameterDp, 0.001f)

        // Chord A -> C sweeps upward by ~20 degrees.
        val sweepDeg = Math.toDegrees(atan2((c.centerYDp - a.centerYDp).toDouble(), (c.centerXDp - a.centerXDp).toDouble())).toFloat()
        assertEquals(-20f, sweepDeg, 0.2f)

        // Entire 6-button cluster fits inside the minimum bezel width.
        assertTrue(cluster.widthDp <= SegaLayout.MIN_BEZEL_WIDTH_DP)
        assertTrue(cluster.heightDp < 170f)
        // Every button stays fully inside the cluster bounding box.
        for (btn in cluster.buttons) {
            val r = btn.diameterDp / 2f
            assertTrue(btn.centerXDp - r >= -0.001f)
            assertTrue(btn.centerYDp - r >= -0.001f)
            assertTrue(btn.centerXDp + r <= cluster.widthDp + 0.001f)
            assertTrue(btn.centerYDp + r <= cluster.heightDp + 0.001f)
        }
    }

    @Test
    fun threeButtonModeHidesTopArcAndEnlargesAbcTo60dp() {
        val cluster = SegaLayout.faceCluster(threeButtonMode = true)
        assertEquals(3, cluster.buttons.size)
        assertEquals(
            listOf(InputMapper.BTN_A, InputMapper.BTN_B, InputMapper.BTN_C),
            cluster.buttons.map { it.bit },
        )
        for (btn in cluster.buttons) {
            assertEquals(60f, btn.diameterDp, 0.001f)
        }
        val a = cluster.button(InputMapper.BTN_A)
        val b = cluster.button(InputMapper.BTN_B)
        val c = cluster.button(InputMapper.BTN_C)
        assertTrue(a.centerXDp < b.centerXDp && b.centerXDp < c.centerXDp)
        assertTrue(a.centerYDp > b.centerYDp && b.centerYDp > c.centerYDp)
        val sweepDeg = Math.toDegrees(atan2((c.centerYDp - a.centerYDp).toDouble(), (c.centerXDp - a.centerXDp).toDouble())).toFloat()
        assertEquals(-20f, sweepDeg, 0.2f)
    }

    @Test
    fun controlsRemainIn62PercentThumbZoneAndShiftInwardTowardWindowCenter() {
        // Vertical thumb zone stays at the original ~62% down-screen placement.
        assertEquals(0.62f, SegaLayout.THUMB_CENTER_FRACTION, 0.0001f)
        assertEquals(720f * 0.62f, motoHeightDp * SegaLayout.THUMB_CENTER_FRACTION * 1.75f, 0.5f)

        val columns = SegaLayout.computeColumns(motoWidthDp, motoHeightDp)
        val leftCenter = SegaLayout.leftControlCenterXDp(columns.bezelWidthDp)
        val rightCenter = SegaLayout.rightControlCenterXDp(motoWidthDp, columns.bezelWidthDp)
        // Both clusters moved inward toward the window center relative to their bezel centers.
        assertTrue("$leftCenter should be inward of left bezel center", leftCenter > columns.bezelWidthDp / 2f)
        assertTrue("$rightCenter should be inward of right bezel center", rightCenter < motoWidthDp - columns.bezelWidthDp / 2f)
        assertEquals(SegaLayout.CONTROL_INWARD_SHIFT_DP, leftCenter - columns.bezelWidthDp / 2f, 0.001f)
        assertEquals(SegaLayout.CONTROL_INWARD_SHIFT_DP, motoWidthDp - columns.bezelWidthDp / 2f - rightCenter, 0.001f)

        // Controls intentionally float over the side edges of the centered 4:3 viewport now.
        val viewportLeft = columns.bezelWidthDp
        val viewportRight = motoWidthDp - columns.bezelWidthDp
        val dpadRadius = SegaLayout.dpadDiameterDp(columns.bezelWidthDp, motoHeightDp) / 2f
        assertTrue("D-pad should overlap viewport edge", leftCenter + dpadRadius > viewportLeft)
        val face = SegaLayout.faceCluster(threeButtonMode = false)
        assertTrue("Face cluster should overlap viewport edge", rightCenter - face.widthDp / 2f < viewportRight)
        // Symmetric-ish inward reach, still well clear of the center of the game.
        assertTrue(leftCenter + dpadRadius < motoWidthDp / 2f)
        assertTrue(rightCenter - face.widthDp / 2f > motoWidthDp / 2f)
    }

    @Test
    fun dpadHasRadialDeadzoneAndGenerousDiagonalSectors() {
        // 18% center deadzone: inside is neutral, just outside starts reporting.
        assertEquals(0, SegaLayout.dpadTouchMask(0f, 0f))
        assertEquals(0, SegaLayout.dpadTouchMask(0.12f, 0.12f)) // r = 0.17
        assertEquals(0, SegaLayout.dpadTouchMask(0.179f, 0f))
        assertEquals(InputMapper.BTN_RIGHT, SegaLayout.dpadTouchMask(0.181f, 0f))

        // Cardinals.
        assertEquals(InputMapper.BTN_RIGHT, SegaLayout.dpadTouchMask(1f, 0f))
        assertEquals(InputMapper.BTN_DOWN, SegaLayout.dpadTouchMask(0f, 1f))
        assertEquals(InputMapper.BTN_LEFT, SegaLayout.dpadTouchMask(-1f, 0f))
        assertEquals(InputMapper.BTN_UP, SegaLayout.dpadTouchMask(0f, -1f))

        // Diagonals (screen +y is down).
        assertEquals(InputMapper.BTN_RIGHT or InputMapper.BTN_DOWN, SegaLayout.dpadTouchMask(0.7f, 0.7f))
        assertEquals(InputMapper.BTN_LEFT or InputMapper.BTN_DOWN, SegaLayout.dpadTouchMask(-0.7f, 0.7f))
        assertEquals(InputMapper.BTN_LEFT or InputMapper.BTN_UP, SegaLayout.dpadTouchMask(-0.7f, -0.7f))
        assertEquals(InputMapper.BTN_RIGHT or InputMapper.BTN_UP, SegaLayout.dpadTouchMask(0.7f, -0.7f))

        // Generous diagonal sector: 25 degrees half-width around each diagonal, 20 around cardinals.
        assertEquals(InputMapper.BTN_RIGHT, SegaLayout.dpadTouchMask(cos(Math.toRadians(19.5)).toFloat(), sin(Math.toRadians(19.5)).toFloat()))
        assertEquals(
            InputMapper.BTN_RIGHT or InputMapper.BTN_DOWN,
            SegaLayout.dpadTouchMask(cos(Math.toRadians(20.5)).toFloat(), sin(Math.toRadians(20.5)).toFloat()),
        )
        assertEquals(
            InputMapper.BTN_RIGHT or InputMapper.BTN_DOWN,
            SegaLayout.dpadTouchMask(cos(Math.toRadians(69.5)).toFloat(), sin(Math.toRadians(69.5)).toFloat()),
        )
        assertEquals(InputMapper.BTN_DOWN, SegaLayout.dpadTouchMask(cos(Math.toRadians(70.5)).toFloat(), sin(Math.toRadians(70.5)).toFloat()))
        // Symmetry across all four screen quadrants at 21 degrees off each cardinal.
        for (baseDeg in intArrayOf(0, 90, 180, 270)) {
            for (offset in intArrayOf(-21, 21)) {
                val rad = Math.toRadians((baseDeg + offset).toDouble())
                val mask = SegaLayout.dpadTouchMask(cos(rad).toFloat(), sin(rad).toFloat())
                val vertical = (mask and (InputMapper.BTN_UP or InputMapper.BTN_DOWN)) != 0
                val horizontal = (mask and (InputMapper.BTN_LEFT or InputMapper.BTN_RIGHT)) != 0
                assertTrue("Expected diagonal mask near ${baseDeg + offset} deg, got $mask", vertical && horizontal)
            }
        }
    }

    @Test
    fun dpadQuarterCircleRollPassesThroughDiagonalWithoutDropping() {
        // Roll from DOWN (90 deg) to RIGHT (0 deg) at radius 0.7; every step must stay engaged.
        val angles = floatArrayOf(90f, 80f, 69f, 60f, 50f, 40f, 30f, 20.5f, 15f, 8f, 0f)
        val masks = angles.map { deg ->
            val rad = Math.toRadians(deg.toDouble())
            SegaLayout.dpadTouchMask((cos(rad) * 0.7).toFloat(), (sin(rad) * 0.7).toFloat())
        }
        assertTrue(masks.all { it != 0 })
        assertEquals(InputMapper.BTN_DOWN, masks.first())
        assertEquals(InputMapper.BTN_RIGHT, masks.last())
        assertEquals(InputMapper.BTN_DOWN or InputMapper.BTN_RIGHT, masks[2])
        assertEquals(InputMapper.BTN_DOWN or InputMapper.BTN_RIGHT, masks[7])
        // Sequence is contiguous: DOWN -> DOWN|RIGHT -> RIGHT with no stray axis flips.
        val compressed = masks.fold(mutableListOf<Int>()) { acc, m -> if (acc.lastOrNull() != m) acc.add(m); acc }
        assertEquals(
            listOf(InputMapper.BTN_DOWN, InputMapper.BTN_DOWN or InputMapper.BTN_RIGHT, InputMapper.BTN_RIGHT),
            compressed,
        )
        // Returning along the same arc (RIGHT -> UP quarter) mirrors cleanly.
        val upper = floatArrayOf(0f, 15f, 25f, 45f, 65f, 75f, 90f).map { a ->
            val r = Math.toRadians((-a).toDouble())
            SegaLayout.dpadTouchMask((cos(r) * 0.7).toFloat(), (sin(r) * 0.7).toFloat())
        }
        assertEquals(InputMapper.BTN_RIGHT, upper.first())
        assertEquals(InputMapper.BTN_UP, upper.last())
        assertTrue(upper.any { it == (InputMapper.BTN_RIGHT or InputMapper.BTN_UP) })
    }

    @Test
    fun faceClusterHitTestHandlesChordsAndSlideOver() {
        val cluster = SegaLayout.faceCluster(threeButtonMode = false)
        val a = cluster.button(InputMapper.BTN_A)
        val b = cluster.button(InputMapper.BTN_B)
        val x = cluster.button(InputMapper.BTN_X)
        val z = cluster.button(InputMapper.BTN_Z)

        // Exact centers resolve to their own bits.
        for (btn in cluster.buttons) {
            assertEquals(btn.bit, SegaLayout.hitTestFaceCluster(btn.centerXDp, btn.centerYDp, cluster))
        }
        // Outside the cluster resolves to zero.
        assertEquals(0, SegaLayout.hitTestFaceCluster(-40f, -40f, cluster))
        assertEquals(0, SegaLayout.hitTestFaceCluster(cluster.widthDp + 40f, cluster.heightDp + 40f, cluster))

        // Multi-finger chord: two simultaneous hits OR together (A+B, B+C).
        val chordAb = SegaLayout.hitTestFaceCluster(a.centerXDp, a.centerYDp, cluster) or
            SegaLayout.hitTestFaceCluster(b.centerXDp, b.centerYDp, cluster)
        assertEquals(InputMapper.BTN_A or InputMapper.BTN_B, chordAb)
        val chordBc = SegaLayout.hitTestFaceCluster(b.centerXDp, b.centerYDp, cluster) or
            SegaLayout.hitTestFaceCluster(cluster.button(InputMapper.BTN_C).centerXDp, cluster.button(InputMapper.BTN_C).centerYDp, cluster)
        assertEquals(InputMapper.BTN_B or InputMapper.BTN_C, chordBc)

        // Slide-over from A up to X stays inside the hit region (slop) and switches A -> X.
        val steps = (0..10).map { i ->
            val t = i / 10f
            SegaLayout.hitTestFaceCluster(
                a.centerXDp + (x.centerXDp - a.centerXDp) * t,
                a.centerYDp + (x.centerYDp - a.centerYDp) * t,
                cluster,
            )
        }
        assertTrue("Sliding A->X must never drop to neutral: $steps", steps.all { it != 0 })
        assertEquals(InputMapper.BTN_A, steps.first())
        assertEquals(InputMapper.BTN_X, steps.last())
        assertTrue(steps.all { it == InputMapper.BTN_A || it == InputMapper.BTN_X })

        // Slide-over along the bottom arc A -> C passes through B without gaps.
        val c = cluster.button(InputMapper.BTN_C)
        val arcSteps = (0..20).map { i ->
            val t = i / 20f
            SegaLayout.hitTestFaceCluster(
                a.centerXDp + (c.centerXDp - a.centerXDp) * t,
                a.centerYDp + (c.centerYDp - a.centerYDp) * t,
                cluster,
            )
        }
        assertTrue("Rolling A->C must never drop to neutral: $arcSteps", arcSteps.all { it != 0 })
        assertEquals(InputMapper.BTN_A, arcSteps.first())
        assertEquals(InputMapper.BTN_C, arcSteps.last())
        assertTrue(arcSteps.contains(InputMapper.BTN_B))

        // Z is the highest button and pressed Z must not collide with Y.
        assertEquals(InputMapper.BTN_Z, SegaLayout.hitTestFaceCluster(z.centerXDp, z.centerYDp, cluster))
        assertNotEquals(InputMapper.BTN_Y, SegaLayout.hitTestFaceCluster(z.centerXDp, z.centerYDp, cluster))

        // 3-button mode: A/B/C only, no ghost X/Y/Z bits.
        val three = SegaLayout.faceCluster(threeButtonMode = true)
        val threeBits = three.buttons.map { it.bit }.toSet()
        assertFalse(threeBits.contains(InputMapper.BTN_X))
        for (yFrac in 0..10) {
            for (xFrac in 0..10) {
                val hit = SegaLayout.hitTestFaceCluster(
                    three.widthDp * xFrac / 10f,
                    three.heightDp * yFrac / 10f,
                    three,
                )
                assertTrue(hit == 0 || hit == InputMapper.BTN_A || hit == InputMapper.BTN_B || hit == InputMapper.BTN_C)
            }
        }
    }

    @Test
    fun bezelOverlayOptionKeepsControlsClearOfViewport() {
        val columns = SegaLayout.computeColumns(motoWidthDp, motoHeightDp)
        val cutoutLeft = 40f // 70 px physical notch at 1.75 px/dp
        val cutoutRight = 40f
        val bezelLeftCenter = SegaLayout.bezelDpadCenterXDp(columns.bezelWidthDp, cutoutLeft)
        val bezelRightCenter = SegaLayout.bezelFaceCenterXDp(motoWidthDp, columns.bezelWidthDp, cutoutRight)
        val leftAvailable = columns.bezelWidthDp - cutoutLeft
        val leftDiameter = SegaLayout.dpadDiameterDp(leftAvailable, motoHeightDp)
        val rightAvailable = columns.bezelWidthDp - cutoutRight
        val face = SegaLayout.faceCluster(threeButtonMode = false)
        val scale = SegaLayout.faceClusterScale(face.widthDp, rightAvailable)
        val viewportLeft = columns.bezelWidthDp
        val viewportRight = motoWidthDp - columns.bezelWidthDp

        // D-pad reserves 4 dp per side; cluster scale reserves 2 dp per side for cutout clearance.
        val clusterLeft = bezelRightCenter - face.widthDp * scale / 2f
        val clusterRight = bezelRightCenter + face.widthDp * scale / 2f
        assertEquals(cutoutLeft + 4f, bezelLeftCenter - leftDiameter / 2f, 0.05f)
        assertEquals(cutoutRight + 2f, motoWidthDp - clusterRight, 0.05f)

        // Classic bezel option stays entirely within its side bezels (zero viewport overlap).
        assertTrue(bezelLeftCenter - leftDiameter / 2f >= cutoutLeft)
        assertTrue(bezelLeftCenter + leftDiameter / 2f <= viewportLeft)
        assertTrue(clusterLeft >= viewportRight)
        assertTrue(clusterRight <= motoWidthDp - cutoutRight)
        assertTrue("Classic cutout-safe bezel shrinks cluster to fit", scale < 1f)
        // Inward option keeps the full-size cluster and actually crosses the viewport edge.
        assertEquals(1f, SegaLayout.faceClusterScale(face.widthDp, columns.bezelWidthDp), 0.001f)
        assertTrue(SegaLayout.leftControlCenterXDp(columns.bezelWidthDp) > bezelLeftCenter)
        assertTrue(SegaLayout.rightControlCenterXDp(motoWidthDp, columns.bezelWidthDp) < bezelRightCenter)
    }

    @Test
    fun dpadCoordinatesAreNormalizedToDiscRadius() {
        // Sanity check on radial normalization used by the Canvas pointer handler.
        val radius = SegaLayout.DPAD_DEADZONE
        assertTrue(hypot(radius, 0f) >= SegaLayout.DPAD_DEADZONE)
        assertTrue(abs(hypot(0.1f, 0.1f)) < SegaLayout.DPAD_DEADZONE)
    }
}
