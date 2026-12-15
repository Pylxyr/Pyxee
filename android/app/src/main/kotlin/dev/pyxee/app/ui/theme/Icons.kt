package dev.pyxee.app.ui.theme

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Pyxee's own icons: 2 dp rounded strokes on a 24 dp grid (the stroke of the seek line), solid only where a shape
 * must read at a glance (play, pause, a liked heart). Drawn in black and tinted where used.
 */
object Icons {
  private fun icon(name: String, vararg strokes: String, fills: List<String> = emptyList()): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
      .apply {
        for (d in strokes) {
          addPath(
            addPathNodes(d),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
          )
        }
        for (d in fills) addPath(addPathNodes(d), fill = SolidColor(Color.Black))
      }
      .build()

  val Home = icon("home", "M4.5 10.2 12 4l7.5 6.2V18.5a1.5 1.5 0 0 1-1.5 1.5h-3.2v-5.2h-5.6V20H6a1.5 1.5 0 0 1-1.5-1.5Z")
  val Search = icon("search", "M10.8 17.6a6.8 6.8 0 1 0 0-13.6 6.8 6.8 0 0 0 0 13.6Z", "M15.8 15.8 20 20")
  val Library = icon("library", "M5 4.5v15", "M9.5 4.5v15", "M14 5.2l4.6 14.3")
  val Play = icon("play", fills = listOf("M7.5 5.6v12.8a1.1 1.1 0 0 0 1.7.93l10-6.4a1.1 1.1 0 0 0 0-1.86l-10-6.4A1.1 1.1 0 0 0 7.5 5.6Z"))
  val Pause =
    icon(
      "pause",
      fills =
        listOf(
          "M7.2 5h2.1a1.2 1.2 0 0 1 1.2 1.2v11.6A1.2 1.2 0 0 1 9.3 19H7.2A1.2 1.2 0 0 1 6 17.8V6.2A1.2 1.2 0 0 1 7.2 5Z",
          "M14.7 5h2.1A1.2 1.2 0 0 1 18 6.2v11.6a1.2 1.2 0 0 1-1.2 1.2h-2.1a1.2 1.2 0 0 1-1.2-1.2V6.2A1.2 1.2 0 0 1 14.7 5Z",
        ),
    )
  val Next =
    icon("next", "M18 6v12", fills = listOf("M5.5 6.7v10.6a1 1 0 0 0 1.55.83l7.8-5.3a1 1 0 0 0 0-1.66l-7.8-5.3a1 1 0 0 0-1.55.83Z"))
  val Previous =
    icon("previous", "M6 6v12", fills = listOf("M18.5 6.7v10.6a1 1 0 0 1-1.55.83l-7.8-5.3a1 1 0 0 1 0-1.66l7.8-5.3a1 1 0 0 1 1.55.83Z"))
  val Shuffle =
    icon("shuffle", "M3.5 7h2.8c4.4 0 6.4 10 10.8 10h3.4", "M3.5 17h2.8c4.4 0 6.4-10 10.8-10h3.4", "M17.8 4.2 20.5 7l-2.7 2.8", "M17.8 14.2l2.7 2.8-2.7 2.8")
  val Repeat =
    icon("repeat", "M4.5 11.5V10a3 3 0 0 1 3-3h12", "M16.8 4.2 19.5 7l-2.7 2.8", "M19.5 12.5V14a3 3 0 0 1-3 3h-12", "M7.2 19.8 4.5 17l2.7-2.8")
  val RepeatOne =
    icon(
      "repeat one",
      "M4.5 11.5V10a3 3 0 0 1 3-3h12",
      "M16.8 4.2 19.5 7l-2.7 2.8",
      "M19.5 12.5V14a3 3 0 0 1-3 3h-12",
      "M7.2 19.8 4.5 17l2.7-2.8",
      "M11.2 10.8 12.4 10v4.2",
    )
  private const val HEART = "M12 19.5s-7.5-4.4-7.5-10A4.2 4.2 0 0 1 12 7a4.2 4.2 0 0 1 7.5 2.5c0 5.6-7.5 10-7.5 10Z"
  val Heart = icon("like", HEART)
  val HeartFilled = icon("liked", fills = listOf(HEART))
  val Queue = icon("queue", "M4 6h12", "M4 11h12", "M4 16h6", fills = listOf("M14 13.4v6.2a.7.7 0 0 0 1.07.6l4.9-3.1a.7.7 0 0 0 0-1.2l-4.9-3.1a.7.7 0 0 0-1.07.6Z"))
  val More =
    icon(
      "more",
      fills = listOf("M12 7.2a1.6 1.6 0 1 0 0-3.2 1.6 1.6 0 0 0 0 3.2Z", "M12 13.6a1.6 1.6 0 1 0 0-3.2 1.6 1.6 0 0 0 0 3.2Z", "M12 20a1.6 1.6 0 1 0 0-3.2 1.6 1.6 0 0 0 0 3.2Z"),
    )
  val Back = icon("back", "M14.5 5 7.5 12l7 7")
  val Lyrics = icon("lyrics", "M12 4a2.5 2.5 0 0 0-2.5 2.5v5a2.5 2.5 0 0 0 5 0v-5A2.5 2.5 0 0 0 12 4Z", "M6.5 11.5a5.5 5.5 0 0 0 11 0", "M12 17v3")
  val Settings = icon("settings", "M4 7.5h8.5", "M17.5 7.5H20", "M15 5v5", "M4 16.5h2.5", "M11.5 16.5H20", "M9 14v5")
  val Down = icon("collapse", "M6 9.5l6 6 6-6")
  val Close = icon("close", "M6.5 6.5l11 11", "M17.5 6.5l-11 11")
  val Plus = icon("add", "M12 5v14", "M5 12h14")
  val Clock = icon("history", "M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16Z", "M12 7.8V12l2.8 1.9")
  val Radio = icon("radio", "M12 13.6a1.6 1.6 0 1 0 0-3.2 1.6 1.6 0 0 0 0 3.2Z", "M8.2 15.8a5.4 5.4 0 0 1 0-7.6", "M15.8 8.2a5.4 5.4 0 0 1 0 7.6", "M5.4 18.6a9.3 9.3 0 0 1 0-13.2", "M18.6 5.4a9.3 9.3 0 0 1 0 13.2")
  val Disc = icon("album", "M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16Z", "M12 14a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z")
  val Person = icon("artist", "M12 12a3.6 3.6 0 1 0 0-7.2 3.6 3.6 0 0 0 0 7.2Z", "M5 19.5c.9-3.2 3.7-5 7-5s6.1 1.8 7 5")
  val ListIcon = icon("playlist", "M4.5 6.5h15", "M4.5 12h15", "M4.5 17.5h9")
  val Drag = icon("reorder", "M7 9h10", "M7 15h10")
  val Download = icon("keep offline", "M12 4.5v10", "M7.5 10.5 12 15l4.5-4.5", "M5 19.5h14")
}
