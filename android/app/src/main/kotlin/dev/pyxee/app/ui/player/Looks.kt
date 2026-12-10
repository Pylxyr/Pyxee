package dev.pyxee.app.ui.player

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Canvas
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.toPath
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableFloatState
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Matrix
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.graphics.shapes.CornerRounding
import androidx.graphics.shapes.Morph
import androidx.graphics.shapes.RoundedPolygon
import androidx.graphics.shapes.rectangle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.pyxee.app.settings.Look
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.theme.Pyxee
import kotlin.math.PI
import kotlin.math.abs

/**
 * Where the cover stands in Now Playing for each look, in the player surface's pixels, and where the song's title
 * starts under it. Glass lets the cover fill the top and melt into the stage (the title is set over its fading foot);
 * the others hold it inside the screen, below the top buttons.
 */
class ArtFrame(val rect: Rect, val contentTop: Float)

fun artFrame(look: Look, width: Float, statusTop: Float, density: Density): ArtFrame =
  with(density) {
    if (look == Look.Glass) return ArtFrame(Rect(0f, 0f, width, width), width - 76.dp.toPx())
    val inset =
      when (look) {
        Look.Vinyl -> 46.dp.toPx()
        Look.Bloom -> 30.dp.toPx()
        else -> 22.dp.toPx()
      }
    val size = width - 2 * inset
    val top = statusTop + 64.dp.toPx()
    val gap = if (look == Look.Vinyl) 30.dp.toPx() else 18.dp.toPx()
    ArtFrame(Rect(inset, top, inset + size, top + size), top + size + gap)
  }

/** Bloom's shapes: the cover takes one of these for each song, always the same one for the same song. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private val bloomShapes: List<RoundedPolygon> by lazy {
  listOf(
    MaterialShapes.Cookie9Sided,
    MaterialShapes.Clover8Leaf,
    MaterialShapes.Sunny,
    MaterialShapes.Cookie12Sided,
    MaterialShapes.SoftBurst,
    MaterialShapes.Flower,
    MaterialShapes.Cookie7Sided,
    MaterialShapes.Puffy,
    MaterialShapes.Clover4Leaf,
    MaterialShapes.Cookie6Sided,
  )
}

/** The rounded square every Bloom shape grows from (the dock's thumbnail), in the shapes' unit square. */
private val bloomSquare: RoundedPolygon by lazy {
  RoundedPolygon.rectangle(width = 1f, height = 1f, rounding = CornerRounding(0.22f), centerX = 0.5f, centerY = 0.5f)
}

fun bloomShapeOf(key: String): RoundedPolygon = bloomShapes[abs(key.hashCode()) % bloomShapes.size]

/**
 * The cover's outline in Bloom: [from] turning into [to] by [t], turned by [degrees] around its centre (the shape
 * turns; the picture in it stays upright). Polygons are in the unit square and scaled to the cover.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
class MorphShape(private val morph: Morph, private val t: Float, private val degrees: Float) : Shape {
  override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
    val path: Path = morph.toPath(t, Path())
    val m = Matrix()
    m.translate(size.width / 2f, size.height / 2f)
    m.rotateZ(degrees)
    m.scale(size.width, size.height)
    m.translate(-0.5f, -0.5f)
    path.transform(m)
    return Outline.Generic(path)
  }
}

/** Bloom's morphs, built once per pair of shapes (each is a few hundred cubic curves worked out). */
class BloomMorphs {
  private val cache = HashMap<Pair<RoundedPolygon, RoundedPolygon>, Morph>()

  fun between(a: RoundedPolygon, b: RoundedPolygon): Morph = cache.getOrPut(a to b) { Morph(a, b) }

  fun grow(to: RoundedPolygon): Morph = between(bloomSquare, to)
}

/**
 * An angle that advances while [running], at [degreesPerSecond], and stays where it is while not: Vinyl's record and
 * Bloom's slowly turning outline. Read it only while drawing (a graphics layer, a draw block), so it costs a redraw of
 * that layer, never a recomposition.
 */
@Composable
fun rememberTurning(running: Boolean, degreesPerSecond: Float): MutableFloatState {
  val angle = remember { mutableFloatStateOf(0f) }
  LaunchedEffect(running, degreesPerSecond) {
    if (!running) return@LaunchedEffect
    var last = withFrameNanos { it }
    while (true) {
      withFrameNanos { now ->
        angle.floatValue = (angle.floatValue + degreesPerSecond * (now - last) / 1_000_000_000f) % 360f
        last = now
      }
    }
  }
  return angle
}

/**
 * Vinyl's ring: the song's progress around the record, a hairline track with the played part in the accent and a dot
 * where the song is. [rect] is the record's frame; the ring stands just outside it. Drawn from the position as it
 * arrives, so it moves without recomposing anything.
 */
@Composable
fun VinylRing(rect: () -> Rect, alpha: () -> Float, durationMs: Long, modifier: Modifier = Modifier) {
  val position = LocalEngine.current.positionMs.collectAsStateWithLifecycle()
  val room = Pyxee.room
  Canvas(
    modifier.layout { m, c ->
      val p = m.measure(Constraints.fixed(c.maxWidth, c.maxHeight))
      layout(c.maxWidth, c.maxHeight) { p.place(0, 0) }
    }
  ) {
    val a = alpha()
    if (a <= 0.01f) return@Canvas
    val r = rect()
    val gap = 14.dp.toPx()
    val ring = Rect(r.left - gap, r.top - gap, r.right + gap, r.bottom + gap)
    val stroke = 3.dp.toPx()
    drawArc(room.line.copy(alpha = a), 0f, 360f, false, ring.topLeft, ring.size, style = Stroke(1.dp.toPx()))
    val sweep = if (durationMs <= 0L) 0f else 360f * (position.value.toFloat() / durationMs).coerceIn(0f, 1f)
    drawArc(room.accent.copy(alpha = a), -90f, sweep, false, ring.topLeft, ring.size, style = Stroke(stroke, cap = StrokeCap.Round))
    val rad = (sweep - 90f) * PI.toFloat() / 180f
    val center = ring.center
    val dot = Offset(center.x + ring.width / 2f * kotlin.math.cos(rad), center.y + ring.height / 2f * kotlin.math.sin(rad))
    drawCircle(room.accent.copy(alpha = a), radius = 5.dp.toPx(), center = dot)
  }
}

/** Animates [to] in from whatever [anim] showed last, 0 to 1, each time [key] changes. */
@Composable
fun rememberChange(key: Any?): Animatable<Float, *> {
  val anim = remember { Animatable(1f) }
  LaunchedEffect(key) {
    anim.snapTo(0f)
    anim.animateTo(1f, Pyxee.Motion.spatial())
  }
  return anim
}

