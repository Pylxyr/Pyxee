package dev.pyxee.app

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

/** The backup rules are an allowlist; the Android 12+ file and the older one must say the same. */
class BackupRulesTest {
  /** Unit tests run in the module's folder. */
  private fun read(name: String) =
    DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(File("src/main/res/xml/$name")).documentElement

  private fun Element.rules(): Set<String> {
    val nodes = getElementsByTagName("*")
    return (0 until nodes.length)
      .map { nodes.item(it) as Element }
      .filter { it.tagName == "include" || it.tagName == "exclude" }
      .mapTo(sortedSetOf()) { "${it.tagName} ${it.getAttribute("domain")}:${it.getAttribute("path")}" }
  }

  private fun Element.section(tag: String) = getElementsByTagName(tag).item(0) as Element

  @Test
  fun everyRuleSetIsTheSameAllowlist() {
    val old = read("backup_rules.xml").rules()
    val modern = read("data_extraction_rules.xml")
    assertEquals(old, modern.section("cloud-backup").rules())
    assertEquals(old, modern.section("device-transfer").rules())
    assertTrue("an allowlist: includes only", old.all { it.startsWith("include ") })
  }

  @Test
  fun whatMustStayOnThePhoneIsNotListed() {
    val listed = read("backup_rules.xml").rules().map { it.substringAfter(':') }
    for (path in listOf("audio-cache.json", "logs", "logs/pyxee.log")) assertTrue(path !in listed)
  }

  @Test
  fun theLibraryIsBackedUpWithoutItsSqliteSideFiles() {
    val listed = read("backup_rules.xml").rules().map { it.substringAfter(':') }
    assertTrue("library.db" in listed)
    // The shared-memory file means nothing on another phone, and a log taken apart from its database can restore a
    // torn copy or bring cleared history back.
    for (path in listOf("library.db-wal", "library.db-shm")) assertTrue("$path is listed", path !in listed)
    assertTrue("no other domain than the app's files", read("backup_rules.xml").rules().all { " file:" in it })
  }
}
