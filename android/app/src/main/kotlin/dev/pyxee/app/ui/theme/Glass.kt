package dev.pyxee.app.ui.theme

import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import dev.pyxee.app.settings.Look
import androidx.annotation.RequiresApi
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalDensity

/**
 * Glass: a surface that shows what lies under it, blurred, bent at its rim like the edge of a lens, lit along the top
 * edge, and tinted with the room so text on it stays readable whatever scrolls beneath.
 *
 * How: the screens are recorded once per frame into a [GraphicsLayer] (the backdrop, [backdropSource]); a [Glass] pane
 * draws that layer shifted to its own place and runs it through a blur, then an AGSL shader that refracts near the
 * edges, splits the colours very slightly there, and adds the rim light. Android 13 and later; Android 12 gets the blur
 * without the lens; older versions a plain tinted surface.
 */
class Backdrop internal constructor(internal val layer: GraphicsLayer) {
  /** Where the recorded content sits, so a pane can find its own place over it. */
  internal var coordinates: LayoutCoordinates? = null
}

val LocalBackdrop = staticCompositionLocalOf<Backdrop?> { null }

@Composable
fun rememberBackdrop(): Backdrop {
  val layer = rememberGraphicsLayer()
  return remember(layer) { Backdrop(layer) }
}

/** Records what this draws into [backdrop] (and still draws it), for the glass above it to show. */
fun Modifier.backdropSource(backdrop: Backdrop): Modifier =
  onPlaced { backdrop.coordinates = it }.drawWithContent {
    backdrop.layer.record { this@drawWithContent.drawContent() }
    drawLayer(backdrop.layer)
  }

/**
 * A pane of glass filling its parent (use it as the first child of a Box): it shows what [backdrop] recorded under
 * it, found from both layouts while drawing, so it follows a drag frame by frame. [corner] is its corner radius in
 * pixels; [opacity] how far the glass has turned into a solid surface of [tint] (0: glass, 1: solid).
 */
@Composable
fun Glass(
  backdrop: Backdrop?,
  corner: () -> Float,
  tint: Color,
  modifier: Modifier = Modifier,
  opacity: () -> Float = { 0f },
) {
  val density = LocalDensity.current
  val ink = LocalLook.current == Look.Ink
  val line = Pyxee.room.line
  val lens = remember { if (Build.VERSION.SDK_INT >= 33) Lens() else null }
  val blur = with(density) { 22f * this.density }
  val self = remember { arrayOfNulls<LayoutCoordinates>(1) }
  Box(
    modifier
      .onPlaced { self[0] = it }
      .graphicsLayer {
        clip = true
        shape = androidx.compose.foundation.shape.RoundedCornerShape(corner())
        if (backdrop != null && Build.VERSION.SDK_INT >= 31) {
          val solid = opacity()
          renderEffect =
            if (solid >= 0.999f) null
            else if (lens != null && Build.VERSION.SDK_INT >= 33) lens.effect(size.width, size.height, corner(), blur, tint, solid)
            else RenderEffect.createBlurEffect(blur, blur, Shader.TileMode.CLAMP).asComposeRenderEffect()
        }
      }
      .drawBehind {
        val solid = opacity()
        if (backdrop != null && Build.VERSION.SDK_INT >= 31 && solid < 0.999f) {
          val from = backdrop.coordinates
          val mine = self[0]
          val o = if (from != null && mine != null && from.isAttached && mine.isAttached) from.localPositionOf(mine, Offset.Zero) else Offset.Zero
          translate(-o.x, -o.y) { drawLayer(backdrop.layer) }
          // Below Android 13 the tint is laid over here; the lens mixes it in itself.
          if (lens == null) drawRect(tint.copy(alpha = 0.62f + 0.38f * solid))
        } else {
          if (ink) {
            // Ink: black, and a hairline where the pane ends.
            drawRect(Color.Black)
            val w = 1.dp.toPx()
            drawRoundRect(line, topLeft = Offset(w / 2f, w / 2f), size = Size(size.width - w, size.height - w), cornerRadius = CornerRadius(corner()), style = Stroke(w))
          } else drawRect(tint.copy(alpha = 1f))
        }
      }
  )
}

@RequiresApi(33)
private class Lens {
  private val shader = RuntimeShader(SOURCE)

  fun effect(width: Float, height: Float, corner: Float, blur: Float, tint: Color, solid: Float): androidx.compose.ui.graphics.RenderEffect {
    shader.setFloatUniform("size", width, height)
    shader.setFloatUniform("radius", corner.coerceAtMost(minOf(width, height) / 2f))
    shader.setFloatUniform("bezel", minOf(corner * 1.15f, minOf(width, height) / 2f))
    shader.setFloatUniform("depth", corner * 0.55f)
    val c = Color(tint.toArgb())
    shader.setFloatUniform("tint", c.red, c.green, c.blue, 0.48f + 0.52f * solid)
    val lens = RenderEffect.createRuntimeShaderEffect(shader, "content")
    val soft = RenderEffect.createBlurEffect(blur, blur, Shader.TileMode.CLAMP)
    // Blur first, then bend: the rim refracts the blurred backdrop, as thick glass would.
    return RenderEffect.createChainEffect(lens, soft).asComposeRenderEffect()
  }

  private companion object {
    const val SOURCE =
      """
      uniform shader content;
      uniform float2 size;
      uniform float radius;
      uniform float bezel;
      uniform float depth;
      uniform float4 tint;

      half4 main(float2 p) {
        float2 h = size * 0.5;
        float2 q = abs(p - h) - (h - radius);
        // How far inside the rounded rectangle this point lies (0 on the edge).
        float inside = -(length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius);
        // The outward normal of the nearest edge.
        float2 s = sign(p - h);
        float2 n = (q.x > 0.0 && q.y > 0.0) ? normalize(q) : (q.x > q.y ? float2(1.0, 0.0) : float2(0.0, 1.0));
        n *= s;
        // 1 at the rim, 0 once past the bezel: the lens bends only near the edge, more steeply the closer it gets.
        float t = clamp(1.0 - inside / bezel, 0.0, 1.0);
        float bend = depth * t * t * t;
        float2 at = p - n * bend;
        half4 c = content.eval(at);
        // A faint split of the colours where the bend is strongest.
        half r = content.eval(p - n * bend * 1.08).r;
        half b = content.eval(p - n * bend * 0.92).b;
        c = half4(r, c.g, b, c.a);
        c.rgb = mix(c.rgb, half3(tint.rgb), half(tint.a));
        // Light from above and to the left catches the rim; a thin bright line, a softer glow inside it.
        float light = clamp(dot(n, normalize(float2(-0.45, -0.9))), 0.0, 1.0);
        float line = smoothstep(1.6, 0.0, inside);
        float glow = t * t * 0.10;
        c.rgb += half3((line * (0.18 + 0.5 * light) + glow * light) * (1.0 - tint.a * 0.5));
        // The opposite rim, darker: depth.
        float shade = clamp(dot(n, normalize(float2(0.45, 0.9))), 0.0, 1.0);
        c.rgb *= half(1.0 - line * shade * 0.25);
        return half4(c.rgb, 1.0);
      }
      """
  }
}

/**
 * Whether glass is in use (the Liquid Glass look, without light effects). When it is not, nothing is recorded for it:
 * the screens are drawn once, not twice, and every pane is a plain surface of its tint.
 */
val LocalGlassOn = staticCompositionLocalOf { true }

/** [backdropSource] while [on]; otherwise nothing is recorded. */
fun Modifier.backdropSource(backdrop: Backdrop, on: Boolean): Modifier = if (on) backdropSource(backdrop) else this

/** The look in use (Settings), for the surfaces that draw differently in each. */
val LocalLook = staticCompositionLocalOf { Look.Glass }
