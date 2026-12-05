; Only manage the watcher registered for this installation. Portable copies share the value.
!define BAAA_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!macro BAAA_ReadWatcher
  ReadRegStr $R0 HKCU "${BAAA_RUN_KEY}" "BAAA.GameWatch"
  StrCpy $R1 '"$INSTDIR\baaa-game-watch.exe" '
  StrLen $R2 $R1
  StrCpy $R2 $R0 $R2
!macroend

!macro BAAA_StopWatcher
  !insertmacro BAAA_ReadWatcher
  ${If} $R1 == $R2
    nsis_tauri_utils::KillProcessCurrentUser "baaa-game-watch.exe"
    Pop $R0
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Let the old shell finish flushing its database and window state before replacing files.
  ClearErrors
  ${GetOptions} $CMDLINE "/BAAAWAITPID=" $R0
  ${IfNot} ${Errors}
    System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i R0) p.R1'
    ${If} $R1 != 0
      System::Call 'kernel32::WaitForSingleObject(p R1, i 30000) i.R0'
      System::Call 'kernel32::CloseHandle(p R1)'
      ${If} $R0 != 0
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ClearErrors
  !insertmacro BAAA_StopWatcher
!macroend
!macro NSIS_HOOK_POSTINSTALL
  !insertmacro BAAA_ReadWatcher
  ${If} $R1 == $R2
    Exec '$R0'
  ${EndIf}
  ; This current-user installer inherits BAAA_DATA_DIR. Relaunch in the same environment.
  ClearErrors
  ${GetOptions} $CMDLINE "/BAAARELAUNCH" $R0
  ${IfNot} ${Errors}
  ${AndIf} $UpdateMode = 1
    ReadEnvStr $R1 "BAAA_UPDATE_RELAUNCH_FLAGS"
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe" $R1'
  ${EndIf}
  ClearErrors
!macroend
!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro BAAA_StopWatcher
!macroend
!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro BAAA_ReadWatcher
  ${If} $UpdateMode <> 1
  ${AndIf} $R1 == $R2
    DeleteRegValue HKCU "${BAAA_RUN_KEY}" "BAAA.GameWatch"
  ${EndIf}
!macroend
