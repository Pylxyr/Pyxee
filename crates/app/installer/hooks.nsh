; Pyxee: what the installer does beyond Tauri's template, through the template's own hooks (see README.md here).
;
; "Delete app data" on the uninstall page removes Pyxee's folders. The Last.fm and Spotify sign-ins are not in them:
; they are entries in the Windows Credential Manager (`VAULT_TARGET` in src/shell/lastfm.rs and src/spotify.rs), so they
; are removed here. An update never deletes anything.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    ; CredDeleteW(name, CRED_TYPE_GENERIC, 0). It does nothing when there is no such entry.
    System::Call 'advapi32::CredDeleteW(w "Pyxee Last.fm session", i 1, i 0)'
    System::Call 'advapi32::CredDeleteW(w "Pyxee Spotify sign-in", i 1, i 0)'
  ${EndIf}
!macroend
