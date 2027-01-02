; UPD-051 — a version installed over one that had the command line removes its program.
!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\folioneer-cli.exe"
!macroend
