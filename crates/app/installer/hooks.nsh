; Pyxee: what the installer does beyond Tauri's template, through the template's own hooks (see README.md here).
;
; "Delete app data" on the uninstall page removes Pyxee's folders. The Last.fm sign-in is not in them: it is an entry
; in the Windows Credential Manager (`VAULT_TARGET` in src/shell/lastfm.rs), so it is removed here. An update never
; deletes anything.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    ; CredDeleteW(name, CRED_TYPE_GENERIC, 0). It does nothing when there is no such entry.
    System::Call 'advapi32::CredDeleteW(w "Pyxee Last.fm session", i 1, i 0)'
  ${EndIf}
!macroend
