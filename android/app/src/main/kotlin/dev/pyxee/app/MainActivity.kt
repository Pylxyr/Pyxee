package dev.pyxee.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.lifecycleScope
import dev.pyxee.app.proto.ProtoApp
import dev.pyxee.engine.Engine
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
  private var engine by mutableStateOf<Engine?>(null)

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    // The engine opens its library and session from disk: never on the main thread. The UI draws at once and fills
    // in when it is ready.
    lifecycleScope.launch {
      engine = withContext(Dispatchers.Default) { Engine.get(applicationContext) }
    }
    val startTab = intent.getStringExtra("tab")
    setContent { ProtoApp(engine, onDrawn = { reportFullyDrawn() }, startTab = startTab) }
  }
}
