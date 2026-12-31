; An update copies files over the old ones, so a file that the new version no longer has would stay.
; This folder only holds what the installer put there. Videos and settings are somewhere else.
!macro NSIS_HOOK_PREINSTALL
  RMDir /r "$INSTDIR\app"
!macroend
