package dev.pyxee.app.ui.player

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.rememberUpdatedState
import android.os.Build
import androidx.compose.animation.core.spring
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import dev.pyxee.app.settings.LocalSettings
import dev.pyxee.app.settings.Look
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.AsyncImage
import dev.pyxee.app.ui.common.Cover
import dev.pyxee.app.ui.common.LocalEngine
import dev.pyxee.app.ui.common.LocalPlayer
import dev.pyxee.app.ui.common.Thumb
import dev.pyxee.app.ui.common.TrackMenu
import dev.pyxee.app.ui.common.likedKeys
import dev.pyxee.app.ui.common.press
import dev.pyxee.app.ui.shell.ArtistRoute
import dev.pyxee.app.ui.shell.LocalNavigation
import dev.pyxee.app.ui.theme.Backdrop
import dev.pyxee.app.ui.theme.Glass
import dev.pyxee.app.ui.theme.Icons
import dev.pyxee.app.ui.theme.Pyxee
import dev.pyxee.engine.CommandDto
import dev.pyxee.engine.EntryDto
import dev.pyxee.engine.LyricsDto
import dev.pyxee.engine.LyricLineDto
import dev.pyxee.engine.PlayerStateDto
import dev.pyxee.engine.RepeatDto
import dev.pyxee.engine.TrackDto
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

/**
 * Behind Now Playing: the cover blurred into light over the whole screen (Android 12+), deepening into the room toward
 * the controls. The cover itself is [HeroCover], drawn over this.
 */
@Composable
fun NowPlayingStage(track: TrackDto, progress: () -> Float, look: Look = Look.Glass, calm: Boolean = false) {
  val room = Pyxee.room
  Box(Modifier.fillMaxSize().graphicsLayer { alpha = (progress() * 1.6f).coerceIn(0f, 1f) }) {
    Box(Modifier.fillMaxSize().background(room.background))
    val cover = track.thumbnail
    // The cover blurred into light for Glass and Vinyl; Bloom stands on its own tones, Ink on black. Light effects: none.
    val blurred = (look == Look.Glass || look == Look.Vinyl) && !calm
    if (look == Look.Bloom) Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to room.raised, 0.55f to room.surface, 1f to room.background)))
    if (blurred && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && cover != null) {
      AsyncImage(
        model = Thumb.candidates(cover, 256).last(),
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = Modifier.fillMaxSize().graphicsLayer { alpha = 0.7f; scaleX = 1.6f; scaleY = 1.6f }.blur(70.dp),
      )
    }
    Box(
      Modifier.fillMaxSize().background(
        Brush.verticalGradient(0f to Color.Transparent, 0.4f to room.background.copy(alpha = 0.35f), 1f to room.background.copy(alpha = 0.92f))
      )
    )
  }
}

/**
 * The playing position between the engine's reports (a few a second), advanced by the frame clock while playing, so a
 * line of lyrics fills smoothly instead of in steps.
 */
@Composable
private fun rememberSmoothPosition(raw: Long, playing: Boolean): () -> Long {
  val frame = remember { mutableLongStateOf(System.nanoTime()) }
  val anchor = remember { longArrayOf(raw, System.nanoTime()) }
  SideEffect {
    if (anchor[0] != raw) {
      anchor[0] = raw
      anchor[1] = System.nanoTime()
    }
  }
  LaunchedEffect(playing) { while (playing) withFrameNanos { frame.longValue = it } }
  return { if (playing) anchor[0] + ((frame.longValue - anchor[1]).coerceIn(0L, 1_500_000_000L) / 1_000_000L) else anchor[0] }
}

/** How much of [line] has been sung at [at]: by its words' timing when it has them, else evenly until [next] starts. */
private fun sungFraction(line: LyricLineDto, next: LyricLineDto?, at: Long): Float {
  val end = next?.timeMs ?: (line.timeMs + 4000)
  val words = line.words
  if (words.isNullOrEmpty()) return ((at - line.timeMs).toFloat() / (end - line.timeMs).coerceAtLeast(1)).coerceIn(0f, 1f)
  val total = words.sumOf { it.text.length }.coerceAtLeast(1)
  var before = 0
  for ((k, w) in words.withIndex()) {
    val wEnd = words.getOrNull(k + 1)?.timeMs ?: end
    if (at < w.timeMs) break
    if (at < wEnd) return ((before + w.text.length * ((at - w.timeMs).toFloat() / (wEnd - w.timeMs).coerceAtLeast(1))) / total).coerceIn(0f, 1f)
    before += w.text.length
  }
  return (before.toFloat() / total).coerceIn(0f, 1f)
}

/**
 * The cover, one element from dock to Now Playing: a thumbnail in the dock, it flies up and opens to the full width of
 * the screen as the player opens, its foot melting into the blurred light under it. [rect] is where it stands for the
 * player's progress, in the player surface's coordinates. Open, drag it sideways past a third of its width for the
 * next or previous song.
 */
@Composable
fun HeroCover(
  track: TrackDto,
  rect: () -> Rect,
  progress: () -> Float,
  swipeable: Boolean,
  onNext: () -> Unit,
  onPrevious: () -> Unit,
  look: Look = Look.Glass,
  playing: Boolean = false,
  calm: Boolean = false,
  /** 0 to 1: the cover steps back behind the full lyrics. */
  veil: () -> Float = { 0f },
  /** Open, a tap shows the lyrics and a long press the song's menu. */
  onTap: () -> Unit = {},
  onLongPress: () -> Unit = {},
) {
  val room = Pyxee.room
  val tap by rememberUpdatedState(onTap)
  val hold by rememberUpdatedState(onLongPress)
  // Vinyl's record turns while the song plays (12 rpm: a record's feel without a blur); Bloom's outline drifts round
  // once in 40 s. Both stop where they are when the music does.
  val turn = rememberTurning(running = playing && (look == Look.Vinyl || (look == Look.Bloom && !calm)), degreesPerSecond = if (look == Look.Vinyl) 72f else 9f)
  val morphs = remember { BloomMorphs() }
  val shapeNow = bloomShapeOf(track.key)
  var shapeBefore by remember { mutableStateOf(shapeNow) }
  val change = remember { Animatable(1f) }
  LaunchedEffect(shapeNow, look) {
    if (look == Look.Bloom && shapeBefore !== shapeNow) {
      change.snapTo(0f)
      // A little past the new shape and back: the cover blooms into it.
      change.animateTo(1f, spring(dampingRatio = 0.55f, stiffness = 160f))
    }
    shapeBefore = shapeNow
  }
  val haptics = LocalHapticFeedback.current
  val scope = rememberCoroutineScope()
  val density = LocalDensity.current
  val shift = remember { Animatable(0f) }
  val small = with(density) { 14.dp.toPx() }
  val hair = with(density) { 1.dp.toPx() }
  Box(
    Modifier
      .layout { m, c ->
        val r = rect()
        val p = m.measure(Constraints.fixed(r.width.roundToInt().coerceAtLeast(1), r.height.roundToInt().coerceAtLeast(1)))
        layout(c.maxWidth, c.maxHeight) { p.placeRelative(r.left.roundToInt(), r.top.roundToInt()) }
      }
      .graphicsLayer {
        val p = progress()
        shape =
          when (look) {
            Look.Glass -> RoundedCornerShape(lerp(small, 0f, (p * 1.4f).coerceIn(0f, 1f)))
            Look.Ink -> RoundedCornerShape(lerp(small, hair * 4f, p))
            Look.Vinyl -> RoundedCornerShape(lerp(small, size.minDimension / 2f, p))
            Look.Bloom ->
              if (p < 0.999f) MorphShape(morphs.grow(shapeNow), p, turn.floatValue * p)
              else MorphShape(morphs.between(shapeBefore, shapeNow), change.value, turn.floatValue)
          }
        if (look == Look.Vinyl) rotationZ = turn.floatValue * p
        clip = true
        compositingStrategy = CompositingStrategy.Offscreen
        translationX = shift.value
        val v = veil()
        alpha = (1f - (abs(shift.value) / (size.width.coerceAtLeast(1f))).coerceIn(0f, 0.6f)) * (1f - 0.86f * v)
        scaleX = 1f - 0.06f * v
        scaleY = 1f - 0.06f * v
      }
      .drawWithContent {
        drawContent()
        val p = progress()
        if (p > 0f && look == Look.Vinyl) {
          // The grooves catch the light in faint rings, and the label's hole sits in the middle.
          val r = size.minDimension / 2f
          for (k in 1..7) drawCircle(Color.Black.copy(alpha = 0.10f * p), radius = r * (0.34f + k * 0.09f), style = Stroke(hair))
          drawCircle(Brush.radialGradient(0.0f to Color.Transparent, 0.3f to Color.Transparent, 0.33f to Color.Black.copy(alpha = 0.35f * p), 1f to Color.Transparent, radius = r))
          drawCircle(room.background.copy(alpha = p), radius = r * 0.045f)
          drawCircle(room.line.copy(alpha = p), radius = r * 0.045f, style = Stroke(hair))
        }
        if (p > 0f && look == Look.Ink) drawRect(room.line.copy(alpha = p), topLeft = Offset(hair / 2f, hair / 2f), size = Size(size.width - hair, size.height - hair), style = Stroke(hair))
        if (p > 0f && look == Look.Glass) {
          // The foot of the art fades out, so the cover melts into its own blurred light instead of ending on a line.
          drawRect(
            Brush.verticalGradient(0f to Color.Black, (1f - 0.42f * p) to Color.Black, 1f to Color.Black.copy(alpha = 1f - p)),
            blendMode = BlendMode.DstIn,
          )
          // A little shade under the status bar and the buttons over the art.
          drawRect(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.32f * p), 0.22f to Color.Transparent))
        }
      }
      .then(
        if (!swipeable) Modifier
        else
          Modifier.pointerInput(Unit) {
            val threshold = size.width / 3f
            detectHorizontalDragGestures(
              onDragEnd = {
                val v = shift.value
                scope.launch {
                  when {
                    v <= -threshold -> { haptics.performHapticFeedback(HapticFeedbackType.Confirm); onNext() }
                    v >= threshold -> { haptics.performHapticFeedback(HapticFeedbackType.Confirm); onPrevious() }
                  }
                  shift.animateTo(0f, Pyxee.Motion.spatial())
                }
              },
              onDragCancel = { scope.launch { shift.animateTo(0f, Pyxee.Motion.spatial()) } },
            ) { change, dx ->
              change.consume()
              scope.launch { shift.snapTo(shift.value + dx * 0.85f) }
            }
          }
          .pointerInput(Unit) {
            detectTapGestures(
              onTap = { tap() },
              onLongPress = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                hold()
              },
            )
          }
      )
  ) {
    AnimatedContent(track.thumbnail, transitionSpec = { fadeIn(Pyxee.Motion.fade()) togetherWith fadeOut(Pyxee.Motion.fade()) }, label = "cover") { c ->
      Cover(c, 720.dp, Modifier.fillMaxSize(), shape = RoundedCornerShape(0.dp))
    }
  }
}

/**
 * Now Playing, over the stage and the hero cover: the song set large where the art melts away, the artist, the seek
 * line, the controls on a slab of glass that bends the cover's light, and what plays next.
 */
@Composable
fun NowPlaying(
  state: PlayerStateDto,
  entry: EntryDto,
  playing: Boolean,
  loading: Boolean,
  progress: () -> Float,
  /** Where the title starts: over the melting foot of the art (Glass), or under the framed cover. */
  contentTop: Dp,
  glass: Backdrop?,
  onCollapse: () -> Unit,
  /** All the song's lyrics in place of the cover (a tap on the cover, or the lyrics button). */
  lyricsView: Boolean = false,
  onLyricsView: (Boolean) -> Unit = {},
) {
  val room = Pyxee.room
  val track = entry.track
  val player = LocalPlayer.current
  val engine = LocalEngine.current
  val navigation = LocalNavigation.current
  val scope = rememberCoroutineScope()
  val liked = track.key in likedKeys()
  val position by engine.positionMs.collectAsStateWithLifecycle()
  var menu by remember { mutableStateOf(false) }
  var queue by remember { mutableStateOf(false) }
  val settled by remember { derivedStateOf { progress() > 0.99f } }
  val index = state.queue.indexOfFirst { it.id == entry.id }
  val upNext = state.queue.getOrNull(index + 1)

  Box(Modifier.fillMaxSize().graphicsLayer { alpha = ((progress() - 0.35f) / 0.5f).coerceIn(0f, 1f) }) {
    Row(Modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = 14.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
      GlassButton(glass, Icons.Down, "Collapse", onCollapse)
      Spacer(Modifier.weight(1f))
      GlassButton(glass, if (lyricsView) Icons.Disc else Icons.Lyrics, if (lyricsView) "Show the cover" else "Show the lyrics") { onLyricsView(!lyricsView) }
      Spacer(Modifier.width(10.dp))
      GlassButton(glass, Icons.More, "More for ${track.title}") { menu = true }
    }
    val settings = LocalSettings.current
    val lyrics by produceState<LyricsDto?>(null, track.key, settings.lyrics || lyricsView) {
      value = null
      if (settings.lyrics || lyricsView) value = try {
        engine.lyrics(track.key, track.title, track.artist, track.durationMs)
      } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
      } catch (_: Exception) {
        LyricsDto.NotFound
      }
    }
    val smooth = rememberSmoothPosition(position, playing)
    val statusTop = with(LocalDensity.current) { WindowInsets.statusBars.getTop(this).toDp() }
    val top by animateDpAsState(if (lyricsView) statusTop + 62.dp else contentTop, Pyxee.Motion.spatial(), label = "top")
    Column(Modifier.fillMaxSize().navigationBarsPadding().padding(top = top).padding(horizontal = 22.dp)) {
      Row(verticalAlignment = Alignment.Bottom) {
        Column(Modifier.weight(1f)) {
          AnimatedContent(track.title, transitionSpec = { fadeIn(Pyxee.Motion.fade()) togetherWith fadeOut(Pyxee.Motion.fade()) }, label = "title") { t ->
            Text(
              t,
              style = Pyxee.Type.poster.copy(fontSize = 36.sp, lineHeight = 40.sp, shadow = Shadow(Color.Black.copy(alpha = 0.5f), blurRadius = 28f)),
              color = room.text,
              maxLines = 1,
              modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 2500),
            )
          }
          Text(
            track.artist,
            style = Pyxee.Type.title.copy(fontSize = 17.sp),
            color = room.accent,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier =
              Modifier.padding(top = 2.dp).clip(RoundedCornerShape(8.dp)).press(label = "Go to ${track.artist}") {
                scope.launch {
                  val id = runCatching { engine.artistFind(track.artist) }.getOrNull() ?: return@launch
                  navigation.open(ArtistRoute(id, track.artist))
                }
              },
          )
        }
        LikeButton(liked) { player.setLiked(track, !liked) }
      }
      statusLine(state)?.let { line -> Text(line, style = Pyxee.Type.body, color = room.accent, modifier = Modifier.padding(top = 6.dp)) }
      val lines = (lyrics as? LyricsDto.Synced)?.lines.orEmpty()
      when {
        lyricsView -> FullLyrics(lyrics, smooth, onSeek = player::seek, modifier = Modifier.weight(7f).fillMaxWidth().padding(vertical = 8.dp))
        settings.lyrics -> LyricLines(lines, position = smooth, modifier = Modifier.weight(2f).fillMaxWidth())
        else -> Spacer(Modifier.weight(2f))
      }
      WavySeek(position = { position }, durationMs = track.durationMs ?: 0L, moving = playing && settled, onSeek = player::seek, modifier = Modifier.fillMaxWidth())
      Spacer(Modifier.weight(1f))
      Controls(glass, state, playing, loading)
      Spacer(Modifier.weight(1f))
      UpNext(upNext, index, state.queue.size, onClick = { queue = true })
      Spacer(Modifier.height(10.dp))
    }
  }
  if (menu) TrackMenu(track, onDismiss = { menu = false })
  if (queue) QueueSheet(state, onDismiss = { queue = false })
}

/**
 * The line being sung, large, and the one after it, quiet; nothing at all for a song without synced lyrics. The lyrics
 * come from the engine (a local .lrc, or LRCLIB) once per song.
 */
@Composable
private fun LyricLines(lines: List<LyricLineDto>, position: () -> Long, modifier: Modifier) {
  val room = Pyxee.room
  val at by remember(lines) { derivedStateOf { lines.indexOfLast { it.timeMs <= position() } } }
  Box(modifier, contentAlignment = Alignment.CenterStart) {
    if (lines.isEmpty()) return@Box
    AnimatedContent(
      at,
      transitionSpec = {
        (fadeIn(Pyxee.Motion.fade()) + slideInVertically { it / 3 }) togetherWith (fadeOut(Pyxee.Motion.fade()) + slideOutVertically { -it / 3 })
      },
      label = "lyric",
    ) { i ->
      Column {
        val line = lines.getOrNull(i)
        var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
        Text(
          line?.text?.ifBlank { "♪" } ?: "♪",
          style = Pyxee.Type.song.copy(fontSize = 24.sp, lineHeight = 30.sp),
          color = room.textDim.copy(alpha = 0.55f),
          maxLines = 2,
          overflow = TextOverflow.Ellipsis,
          onTextLayout = { layout = it },
          modifier =
            Modifier.graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
              drawContent()
              val l = layout ?: return@drawWithContent
              if (line == null) return@drawWithContent
              // Karaoke: what has been sung lights up, line by wrapped line, in a sweep from the accent to white.
              val widths = (0 until l.lineCount).map { l.getLineRight(it) - l.getLineLeft(it) }
              var filled = sungFraction(line, lines.getOrNull(i + 1), position()) * widths.sum()
              val sweep = Brush.horizontalGradient(listOf(room.accent, room.text), 0f, size.width)
              for (k in 0 until l.lineCount) {
                val w = filled.coerceIn(0f, widths[k])
                if (w <= 0f) break
                drawRect(sweep, Offset(l.getLineLeft(k), l.getLineTop(k)), androidx.compose.ui.geometry.Size(w, l.getLineBottom(k) - l.getLineTop(k)), blendMode = BlendMode.SrcAtop)
                filled -= widths[k]
              }
            },
        )
        lines.getOrNull(i + 1)?.text?.takeIf { it.isNotBlank() }?.let {
          Text(it, style = Pyxee.Type.title, color = room.textDim, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
        }
      }
    }
  }
}

/**
 * Every line of the song's lyrics, the one being sung lit and kept in view; a tap on a line plays from there. Lyrics
 * without timing scroll as text; a song without any says so.
 */
@Composable
private fun FullLyrics(lyrics: LyricsDto?, position: () -> Long, onSeek: (Long) -> Unit, modifier: Modifier) {
  val room = Pyxee.room
  // The lines fade out at the top and bottom edges instead of being cut.
  val fade =
    Modifier.graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
      drawContent()
      drawRect(Brush.verticalGradient(0f to Color.Transparent, 0.1f to Color.Black, 0.86f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
    }
  when (lyrics) {
    is LyricsDto.Synced -> {
      val lines = lyrics.lines
      val at by remember(lines) { derivedStateOf { lines.indexOfLast { it.timeMs <= position() } } }
      val list = rememberLazyListState()
      var height by remember { mutableIntStateOf(0) }
      // The line being sung a third of the way down; not while the listener scrolls through them.
      LaunchedEffect(at, height) { if (at >= 0 && height > 0 && !list.isScrollInProgress) list.animateScrollToItem(at, -height / 3) }
      LazyColumn(modifier.then(fade).onSizeChanged { height = it.height }, state = list, contentPadding = PaddingValues(vertical = 40.dp)) {
        itemsIndexed(lines, key = { i, _ -> i }) { i, line ->
          val now = i == at
          val alpha by animateFloatAsState(if (now) 1f else if (i < at) 0.82f else 0.94f, Pyxee.Motion.fade(), label = "line")
          Text(
            line.text.ifBlank { "♪" },
            style = Pyxee.Type.song.copy(fontSize = 26.sp, lineHeight = 33.sp),
            color = if (now) room.text else room.textDim,
            modifier =
              Modifier.fillMaxWidth()
                .graphicsLayer { this.alpha = alpha }
                .clip(RoundedCornerShape(10.dp))
                .semantics { selected = now }
                .background(if (now) room.raised else Color.Transparent)
                .press(pressed = 0.98f, label = "Play from this line") { onSeek(line.timeMs) }
                .padding(horizontal = 12.dp, vertical = 9.dp),
          )
        }
      }
    }
    is LyricsDto.Plain ->
      Text(
        lyrics.text,
        style = Pyxee.Type.title.copy(lineHeight = 28.sp),
        color = room.text,
        modifier = modifier.then(fade).verticalScroll(rememberScrollState()).padding(vertical = 36.dp),
      )
    else ->
      Box(modifier, contentAlignment = Alignment.Center) {
        val text = when (lyrics) { null -> "Finding the lyrics…"; LyricsDto.Instrumental -> "An instrumental: no words to sing"; else -> "No lyrics for this song" }
        Text(text, style = Pyxee.Type.title, color = room.textDim)
      }
  }
}

/** Shuffle, previous, play, next and repeat on one slab of glass: the cover's light shows through it, bent at the rim. */
@Composable
private fun Controls(glass: Backdrop?, state: PlayerStateDto, playing: Boolean, loading: Boolean) {
  val room = Pyxee.room
  val player = LocalPlayer.current
  val corner = with(LocalDensity.current) { 34.dp.toPx() }
  Box(Modifier.fillMaxWidth().height(96.dp)) {
    Glass(glass, corner = { corner }, tint = room.surface, modifier = Modifier.matchParentSize())
    Row(Modifier.fillMaxSize().padding(horizontal = 10.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
      Toggle(Icons.Shuffle, "Shuffle", on = state.shuffle) { player.command(CommandDto.SetShuffle(!state.shuffle)) }
      Transport(Icons.Previous, "Previous", player::previous)
      PlayShape(playing = playing, loading = loading, onClick = player::toggle, size = 72.dp)
      Transport(Icons.Next, "Next", player::next)
      val nextRepeat = when (state.repeat) { RepeatDto.Off -> RepeatDto.All; RepeatDto.All -> RepeatDto.One; RepeatDto.One -> RepeatDto.Off }
      Toggle(
        if (state.repeat == RepeatDto.One) Icons.RepeatOne else Icons.Repeat,
        when (state.repeat) { RepeatDto.Off -> "Repeat"; RepeatDto.All -> "Repeat all"; RepeatDto.One -> "Repeat one" },
        on = state.repeat != RepeatDto.Off,
      ) { player.command(CommandDto.SetRepeat(nextRepeat)) }
    }
  }
}

@Composable
private fun Transport(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
  Box(Modifier.size(56.dp).clip(CircleShape).press(pressed = 0.85f, label = label, onClick = onClick), contentAlignment = Alignment.Center) {
    Icon(icon, label, Modifier.size(32.dp), tint = Pyxee.room.text)
  }
}

/** A round button of glass, for the controls that float over the art. */
@Composable
private fun GlassButton(glass: Backdrop?, icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
  val corner = with(LocalDensity.current) { 22.dp.toPx() }
  Box(Modifier.size(44.dp).clip(CircleShape).press(pressed = 0.88f, label = label, onClick = onClick), contentAlignment = Alignment.Center) {
    Glass(glass, corner = { corner }, tint = Pyxee.room.surface, modifier = Modifier.matchParentSize())
    Icon(icon, label, Modifier.size(22.dp), tint = Pyxee.room.text)
  }
}

/** A heart that fills with the accent and gives a little bounce when a song is liked. */
@Composable
private fun LikeButton(liked: Boolean, onClick: () -> Unit) {
  val room = Pyxee.room
  val haptics = LocalHapticFeedback.current
  val scale by animateFloatAsState(if (liked) 1f else 0.92f, androidx.compose.animation.core.spring(dampingRatio = 0.35f, stiffness = 600f), label = "like")
  Box(
    Modifier.size(52.dp).clip(Pyxee.Shape.pill).press(pressed = 0.85f, label = if (liked) "Remove from liked songs" else "Like") {
      haptics.performHapticFeedback(if (liked) HapticFeedbackType.ToggleOff else HapticFeedbackType.ToggleOn)
      onClick()
    },
    contentAlignment = Alignment.Center,
  ) {
    Icon(
      if (liked) Icons.HeartFilled else Icons.Heart,
      // The name TalkBack reads (the button's label says what a tap does): the heart alone has none.
      if (liked) "Liked" else "Not liked",
      Modifier.size(28.dp).graphicsLayer { scaleX = scale; scaleY = scale },
      tint = if (liked) room.accent else room.text,
    )
  }
}

/** Shuffle or repeat: the icon in the accent with a dot under it when on. */
@Composable
private fun Toggle(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, on: Boolean, onClick: () -> Unit) {
  val room = Pyxee.room
  Box(
    Modifier.size(48.dp).clip(Pyxee.Shape.pill).press(pressed = 0.88f, label = label, onClick = onClick).drawBehind {
      if (on) drawCircle(room.accent, radius = 2.dp.toPx(), center = androidx.compose.ui.geometry.Offset(center.x, size.height - 7.dp.toPx()))
    },
    contentAlignment = Alignment.Center,
  ) {
    Icon(icon, label, Modifier.size(24.dp), tint = if (on) room.accent else room.textDim)
  }
}

/** What plays next, and where in the queue this song is: opens the queue. */
@Composable
private fun UpNext(next: EntryDto?, index: Int, total: Int, onClick: () -> Unit) {
  val room = Pyxee.room
  Row(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).press(pressed = 0.98f, label = "Open the queue", onClick = onClick).padding(vertical = 8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (next != null) Cover(next.track.thumbnail, 40.dp, Modifier.size(40.dp), shape = RoundedCornerShape(10.dp))
    else Icon(Icons.Queue, null, Modifier.size(24.dp), tint = room.textDim)
    Column(Modifier.weight(1f).padding(start = 12.dp)) {
      Text(if (next != null) "Up next" else "Nothing queued after this", style = Pyxee.Type.small, color = room.textDim)
      if (next != null) Text(next.track.title, style = Pyxee.Type.title, color = room.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    if (index >= 0 && total > 1) Text("${index + 1} of $total", style = Pyxee.Type.time, color = room.textDim)
    Icon(Icons.Queue, "Queue", Modifier.padding(start = 10.dp).size(22.dp), tint = room.text)
  }
}
