; Tauri's stock NSIS template recursively removes the entire bundle-ID directory
; when this box is checked. Both the legacy data and v1 worktrees live there.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
    MessageBox MB_OK|MB_ICONEXCLAMATION "UAW keeps earlier data and worktrees. Clear the delete-data checkbox and retry. To remove a profile separately, see the backup and removal guide." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ClearErrors
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --remove-scheduler' $0
    ${If} ${Errors}
    ${OrIf} $0 != 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "UAW could not confirm scheduler cleanup. Disable automations, quit UAW, check Task Scheduler and retry." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
!macroend
