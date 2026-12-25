package com.flick.app.ui.components

import android.content.Context
import android.media.MediaPlayer
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/*
 * The boost effect of Asphalt, burst B, drawn on any content: a cyan bar, a few zoomed and cut copies, thin lines,
 * a hologram that fades back to the real thing. Every number comes from the frames of the original video, 1920 by
 * 1080 pixels at 30 images a second. The frames are written in the pixels of the part of the video that holds the
 * piece (REF), and are turned into fractions of the size of the content that wears the effect.
 */

private const val REF_X = 1040f
private const val REF_Y = 445f
private const val REF_W = 250f
private const val REF_H = 292f

/** Where the picture splits into a left and a right half, in the video. */
private const val POP_X = 1085f

/** One image of the video lasts this long. */
private const val TICK_MS = 1000f / 30f

private enum class Kind { Cyan, White, Pale, Ghost }

private class Bar(val kind: Kind, val x: Float, val y: Float, val w: Float, val h: Float, val alpha: Float = 1f)

/** The content zoomed by [scale] around its middle and moved by ([dx], [dy]), in pixels of the video. */
private class Move(val scale: Float, val dx: Float, val dy: Float, val alpha: Float = 1f)

private class Step(
    val ticks: Int,
    val move: Move? = null,
    val slice: Pair<Move, Move>? = null,
    val back: List<Bar> = emptyList(),
    val front: List<Bar> = emptyList(),
    val ghost: Int? = null,
)

/** The look of the hologram: the strength of the halo, of the neon edge, the tint from 0 to 1 and the halo size. */
private class Ghost(val ticks: Int, val halo: Float, val neon: Float, val tint: Float, val size: Float)

private val GHOSTS = listOf(
    Ghost(1, .26f, 1f, 0f, .8f),
    Ghost(3, .56f, 1f, 0f, .9f),
    Ghost(1, .84f, .8f, 0f, 1f),
    Ghost(1, 1f, .4f, .1f, 1.08f),
    Ghost(1, .98f, .25f, .5f, 1.1f),
    Ghost(2, .91f, .12f, 1f, 1.1f),
)

private fun cyan(x: Float, y: Float, w: Float, h: Float, a: Float = 1f) = Bar(Kind.Cyan, x, y, w, h, a)
private fun pale(x: Float, y: Float, w: Float, h: Float, a: Float) = Bar(Kind.Pale, x, y, w, h, a)

private val BURST_B: List<Step> = buildList {
    // The start: the real image, then a translucent bar.
    add(Step(1))
    add(Step(1, front = listOf(Bar(Kind.Ghost, 1100f, 528f, 180f, 51f, .38f))))
    // Three large bars, the piece shrinking and shaking.
    add(Step(1, move = Move(1f, 0f, 0f, .55f), front = listOf(cyan(1006f, 456f, 353f, 46f), cyan(936f, 558f, 498f, 98f, .92f), cyan(942f, 622f, 284f, 98f, .92f))))
    add(Step(1, move = Move(1f, 5f, -20f), front = listOf(cyan(1010f, 618f, 350f, 46f, .9f))))
    add(Step(1, move = Move(.95f, -17f, -16f), front = listOf(cyan(1008f, 628f, 352f, 24f), Bar(Kind.White, 1158f, 452f, 48f, 308f))))
    // The zoom, with pale blocks behind it.
    add(
        Step(
            2,
            move = Move(1.24f, 4f, -9f, .55f),
            back = listOf(pale(966f, 493f, 430f, 227f, .5f), pale(1015f, 493f, 335f, 267f, .42f)),
            front = listOf(cyan(942f, 558f, 486f, 98f, .95f), cyan(942f, 622f, 284f, 98f, .95f)),
        ),
    )
    // The cut: the left half and the right half drift apart.
    add(
        Step(
            1,
            slice = Move(1.18f, -19f, 7f) to Move(1.48f, 9f, -15f),
            back = listOf(pale(967f, 534f, 429f, 144f, .82f)),
            front = listOf(cyan(1008f, 616f, 74f, 48f), cyan(1316f, 616f, 44f, 48f)),
        ),
    )
    add(Step(1, slice = Move(1.04f, -11f, 5f) to Move(1.48f, 9f, -15f), front = listOf(cyan(1008f, 624f, 76f, 34f))))
    // The hologram: a faded copy with a neon edge and a halo, that turns back to the real colours.
    GHOSTS.forEachIndexed { index, ghost -> add(Step(ghost.ticks, move = Move(1f, 0f, 0f, .92f), ghost = index)) }
    // The last image: the piece as it is, with a faint bar.
    add(Step(1, front = listOf(Bar(Kind.Ghost, 1040f, 530f, 290f, 50f, .38f))))
}

private val CYAN = Color(0xFF56ECF7)

/**
 * Draws the effect on [content] each time [trigger] goes up. At 0 nothing plays, and the content is drawn as it is.
 * [speed] makes it faster above 1 and slower below.
 */
@Composable
fun GlitchBox(trigger: Int, modifier: Modifier = Modifier, speed: Float = 1f, content: @Composable () -> Unit) {
    var step by remember { mutableStateOf<Step?>(null) }
    LaunchedEffect(trigger) {
        if (trigger == 0) return@LaunchedEffect
        for (next in BURST_B) {
            step = next
            delay((next.ticks * TICK_MS / speed).toLong().coerceAtLeast(1L))
        }
        step = null
    }
    Box(
        modifier.drawWithContent {
            val current = step
            if (current == null) drawContent() else drawGlitch(current)
        },
    ) { content() }
}

private fun ContentDrawScope.drawGlitch(step: Step) {
    val w = size.width
    val h = size.height
    val ghost = step.ghost?.let { GHOSTS[it] }
    if (ghost != null) drawHalo(ghost)
    step.back.forEach { drawBar(it) }
    val slice = step.slice
    if (slice != null) {
        val split = (POP_X - REF_X) / REF_W * w
        clipRect(left = -w * 2, top = -h * 2, right = split, bottom = h * 3) { this@drawGlitch.drawMoved(slice.first, null) }
        clipRect(left = split, top = -h * 2, right = w * 3, bottom = h * 3) { this@drawGlitch.drawMoved(slice.second, null) }
    } else {
        drawMoved(step.move ?: Move(1f, 0f, 0f), ghost)
    }
    step.front.forEach { drawBar(it) }
}

/** Draws the content once, zoomed and moved, with its opacity and, for the hologram, the faded colours. */
private fun ContentDrawScope.drawMoved(move: Move, ghost: Ghost?) {
    val w = size.width
    val h = size.height
    withTransform({
        translate(move.dx / REF_W * w, move.dy / REF_H * h)
        scale(move.scale, move.scale, pivot = Offset(w / 2f, h / 2f))
    }) {
        val paint = Paint().apply {
            alpha = move.alpha
            if (ghost != null) colorFilter = ColorFilter.colorMatrix(ghostMatrix(ghost.tint))
        }
        drawIntoCanvas { canvas ->
            canvas.saveLayer(Rect(-w, -h, w * 2f, h * 2f), paint)
            this@drawMoved.drawContent()
            canvas.restore()
        }
        if (ghost != null) drawNeon(ghost)
    }
}

/** The faded grey of the hologram, turned toward cyan as [tint] goes from 0 to 1. Offsets are in the 0 to 255 range. */
private fun ghostMatrix(tint: Float): ColorMatrix {
    val from = arrayOf(floatArrayOf(.48f, .43f), floatArrayOf(.35f, .60f), floatArrayOf(.57f, .58f))
    val to = arrayOf(floatArrayOf(.60f, .36f), floatArrayOf(.68f, .40f), floatArrayOf(.865f, .39f))
    val values = FloatArray(20)
    for (row in 0..2) {
        val slope = from[row][0] + (to[row][0] - from[row][0]) * tint
        val offset = from[row][1] + (to[row][1] - from[row][1]) * tint
        values[row * 5 + 0] = slope * .2126f
        values[row * 5 + 1] = slope * .7152f
        values[row * 5 + 2] = slope * .0722f
        values[row * 5 + 4] = offset * 255f
    }
    values[15 + 3] = 1f
    return ColorMatrix(values)
}

/** The soft light behind the hologram. */
private fun DrawScope.drawHalo(ghost: Ghost) {
    val radius = maxOf(size.width, size.height) * 1.5f * ghost.size
    val brush = Brush.radialGradient(
        0f to Color(0xFFA8E2FC).copy(alpha = .9f),
        .55f to Color(0xFFA8E2FC).copy(alpha = .45f),
        1f to Color(0xFFA8E2FC).copy(alpha = 0f),
        center = Offset(size.width / 2f, size.height / 2f),
        radius = radius,
    )
    drawCircle(brush = brush, radius = radius, center = Offset(size.width / 2f, size.height / 2f), alpha = ghost.halo * .9f)
}

/** The neon edge of the hologram: a cyan line around the content, with a wider one that glows. */
private fun DrawScope.drawNeon(ghost: Ghost) {
    val corner = androidx.compose.ui.geometry.CornerRadius(14.dp.toPx())
    drawRoundRect(CYAN.copy(alpha = ghost.neon * .35f), cornerRadius = corner, style = Stroke(width = 10.dp.toPx()))
    drawRoundRect(CYAN.copy(alpha = ghost.neon * .9f), cornerRadius = corner, style = Stroke(width = 2.5.dp.toPx()))
}

private fun DrawScope.drawBar(bar: Bar) {
    val left = (bar.x - REF_X) / REF_W * size.width
    val top = (bar.y - REF_Y) / REF_H * size.height
    val width = bar.w / REF_W * size.width
    val height = bar.h / REF_H * size.height
    val topLeft = Offset(left, top)
    val box = androidx.compose.ui.geometry.Size(width, height)
    when (bar.kind) {
        Kind.Cyan -> drawRect(CYAN, topLeft, box, alpha = bar.alpha)
        Kind.Pale -> drawRect(Color.White, topLeft, box, alpha = bar.alpha)
        Kind.White -> drawRect(
            Brush.verticalGradient(listOf(Color(0xFFF2EEF5), Color(0xFFD8D1E3)), startY = top, endY = top + height),
            topLeft,
            box,
            alpha = bar.alpha,
        )
        Kind.Ghost -> drawRect(
            Brush.horizontalGradient(
                0f to CYAN.copy(alpha = 0f),
                .28f to CYAN,
                .72f to CYAN,
                1f to CYAN.copy(alpha = 0f),
                startX = left,
                endX = left + width,
            ),
            topLeft,
            box,
            alpha = bar.alpha,
        )
    }
}

/**
 * The sound that goes with the effect. It plays `res/raw/glitch` (an mp3, a wav or an ogg file with that name) if the
 * file is in the app, and does nothing otherwise, so the effect works without it.
 */
object GlitchSound {
    fun play(context: Context) {
        val id = context.resources.getIdentifier("glitch", "raw", context.packageName)
        if (id == 0) return
        runCatching {
            MediaPlayer.create(context, id)?.apply {
                setOnCompletionListener { it.release() }
                start()
            }
        }
    }
}
