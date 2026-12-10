package dev.pyxee.app.ui.common

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.pyxee.engine.Engine
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** The process's engine, for every screen. */
val LocalEngine = staticCompositionLocalOf<Engine> { error("no engine") }

/** What a screen shows while it asks the engine: loading, the answer, or why there is none. */
sealed interface Loadable<out T> {
  data object Loading : Loadable<Nothing>

  data class Ready<T>(val value: T) : Loadable<T>

  data class Failed(val message: String) : Loadable<Nothing>
}

/**
 * One answer from the engine, kept by the screen's ViewModel: it survives turning the phone and coming back to the
 * screen from another, and is asked for again only on [refresh].
 */
class Load<T>(private val fetch: suspend () -> T) : ViewModel() {
  private val _state = MutableStateFlow<Loadable<T>>(Loadable.Loading)
  val state: StateFlow<Loadable<T>> = _state.asStateFlow()

  init {
    refresh()
  }

  /** Asks again; what is shown stays until the new answer is in (no flash of "loading"). */
  fun refresh() {
    viewModelScope.launch {
      _state.value =
        try {
          Loadable.Ready(fetch())
        } catch (e: kotlinx.coroutines.CancellationException) {
          throw e
        } catch (e: Exception) {
          if (_state.value is Loadable.Ready) return@launch
          Loadable.Failed(e.message ?: e.javaClass.simpleName)
        }
    }
  }
}

/** A screen's answer from the engine, under [key] in the screen's ViewModel store. */
@Composable
fun <T> rememberLoad(key: String, fetch: suspend (Engine) -> T): Pair<Loadable<T>, () -> Unit> {
  val engine = LocalEngine.current
  val load = viewModel(key = key) { Load { fetch(engine) } }
  val state by load.state.collectAsStateWithLifecycle()
  return state to load::refresh
}
