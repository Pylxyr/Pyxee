package dev.pyxee.app.ui.theme

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.DeviceFontFamilyName
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/** The room in use, its colours animated: read it with `Pyxee.room`. */
private val LocalRoom = compositionLocalOf { Room.Default }

/** Pyxee's design tokens (DESIGN-ANDROID.md on the dev branch). */
object Pyxee {
  val room: Room
    @Composable get() = LocalRoom.current

  /** The condensed display face: titles and big numbers. The system's; the default sans where it has none. */
  val Display =
    FontFamily(
      Font(DeviceFontFamilyName("sans-serif-condensed"), FontWeight.Bold),
      Font(DeviceFontFamilyName("sans-serif-condensed"), FontWeight.Black),
      Font(DeviceFontFamilyName("sans-serif-condensed"), FontWeight.Medium),
    )

  object Type {
    /** A screen's title: Home, Library, an artist's name. Plain and compact: the covers carry the screen, not it. */
    val screen = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 28.sp, lineHeight = 34.sp, letterSpacing = (-0.015).em)
    /** The line over a screen's title: the part of the day, what a page is. */
    val eyebrow = TextStyle(fontWeight = FontWeight.Medium, fontSize = 13.sp, lineHeight = 16.sp, letterSpacing = 0.02.em)
    /** The large condensed face Now Playing's looks set a song in. */
    val poster = TextStyle(fontFamily = Display, fontWeight = FontWeight.Black, fontSize = 40.sp, lineHeight = 42.sp, letterSpacing = (-0.02).em)
    /** The song in Now Playing. */
    val song = TextStyle(fontFamily = Display, fontWeight = FontWeight.Bold, fontSize = 28.sp, lineHeight = 32.sp, letterSpacing = (-0.01).em)
    /** A shelf's title. */
    val section = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 18.sp, lineHeight = 24.sp, letterSpacing = (-0.005).em)
    val title = TextStyle(fontWeight = FontWeight.Medium, fontSize = 15.sp, lineHeight = 20.sp)
    val body = TextStyle(fontWeight = FontWeight.Normal, fontSize = 14.sp, lineHeight = 19.sp)
    val small = TextStyle(fontWeight = FontWeight.Normal, fontSize = 12.sp, lineHeight = 16.sp, letterSpacing = 0.01.em)
    /** Labels under the dock's destinations, chips. */
    val label = TextStyle(fontWeight = FontWeight.Medium, fontSize = 12.sp, lineHeight = 14.sp, letterSpacing = 0.02.em)
    /** Times beside the seek line: figures of one width, so they do not jitter. */
    val time = TextStyle(fontWeight = FontWeight.Medium, fontSize = 12.sp, fontFeatureSettings = "tnum")
  }

  object Shape {
    val surface = RoundedCornerShape(22.dp)
    val card = RoundedCornerShape(12.dp)
    val cover = RoundedCornerShape(10.dp)
    val coverSmall = RoundedCornerShape(6.dp)
    /** The dock's top edge. */
    val dock = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)
    val pill = RoundedCornerShape(percent = 50)
  }

  /**
   * Springs for what moves in space, short tweens for fades. All of them follow the system's animator scale (Compose
   * reads it): with animations removed, they finish at once.
   */
  object Motion {
    fun <T> spatial(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.82f, stiffness = 380f)
    fun <T> spatialFast(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.7f, stiffness = 900f)
    fun <T> effects(): FiniteAnimationSpec<T> = spring(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = 200f)
    val emphasizedDecelerate = CubicBezierEasing(0.05f, 0.7f, 0.1f, 1f)
    fun <T> fade(): FiniteAnimationSpec<T> = tween(180, easing = emphasizedDecelerate)
    val slide: FiniteAnimationSpec<IntOffset> = spring(dampingRatio = 0.9f, stiffness = 500f)
  }
}

/**
 * The theme: [room]'s colours, animated to the new room when it changes (the light changing in a room, not a cut),
 * and handed to Material's components as their colour scheme so a text field or a slider matches.
 */
@Composable
fun PyxeeTheme(room: Room, content: @Composable () -> Unit) {
  val spec: AnimationSpec<Color> = spring(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = 60f)
  val background by animateColorAsState(room.background, spec, label = "background")
  val surface by animateColorAsState(room.surface, spec, label = "surface")
  val raised by animateColorAsState(room.raised, spec, label = "raised")
  val accent by animateColorAsState(room.accent, spec, label = "accent")
  val onAccent by animateColorAsState(room.onAccent, spec, label = "onAccent")
  val text by animateColorAsState(room.text, spec, label = "text")
  val textDim by animateColorAsState(room.textDim, spec, label = "textDim")
  val line by animateColorAsState(room.line, spec, label = "line")
  val glow by animateColorAsState(room.glow, spec, label = "glow")
  val now = Room(background, surface, raised, accent, onAccent, text, textDim, line, glow)
  val scheme =
    darkColorScheme(
      primary = accent,
      onPrimary = onAccent,
      background = background,
      onBackground = text,
      surface = background,
      onSurface = text,
      surfaceVariant = raised,
      onSurfaceVariant = textDim,
      surfaceContainer = surface,
      surfaceContainerHigh = raised,
      surfaceContainerHighest = raised,
      surfaceContainerLow = surface,
      outline = line,
      outlineVariant = line,
      secondaryContainer = raised,
      onSecondaryContainer = text,
    )
  MaterialTheme(
    colorScheme = scheme,
    typography = Typography(bodyLarge = Pyxee.Type.title, bodyMedium = Pyxee.Type.body, labelLarge = Pyxee.Type.label),
    shapes = Shapes(large = Pyxee.Shape.surface, medium = Pyxee.Shape.card),
  ) {
    CompositionLocalProvider(LocalRoom provides now, content = content)
  }
}
