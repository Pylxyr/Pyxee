package dev.pyxee.app

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Test

/** Only the benchmark build can be profiled from the shell; a release and the dev build cannot. */
class ProfilingTest {
  /** Unit tests run in the module's folder. */
  private fun profileable(sourceSet: String) =
    DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(File("src/$sourceSet/AndroidManifest.xml"))
      .getElementsByTagName("profileable").length

  @Test
  fun onlyTheBenchmarkBuildIsProfileable() {
    assertEquals("the main manifest, merged into every release build", 0, profileable("main"))
    assertEquals(1, profileable("benchmark"))
  }
}