; Never run the per-user asset cleanup CLI as an elevated machine uninstaller.
!ifndef DEEPAGENT_MACHINE
  !include "${__FILEDIR__}\hooks.nsh"

  ; The published updater is currentUser only. Do not create a shadow copy
  ; when a machine installation is already registered.
  !macro NSIS_HOOK_PREINSTALL
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
    ${If} $0 != ""
      MessageBox MB_OK|MB_ICONEXCLAMATION "请使用 DeepAgent Studio 品牌安装程序升级所有用户版本。" /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  !macroend
!endif
!ifndef DEEPAGENT_OPTIONS_HELPER
  !define DEEPAGENT_OPTIONS_HELPER "${__FILEDIR__}\..\binaries\deepagent-install-options.exe"
!endif

; Keep this helper outside Tauri's resource file list: it must survive until
; un.onUninstSuccess, after the regular files have been removed.
!macro NSIS_HOOK_POSTINSTALL
  SetOutPath "$INSTDIR"
  File "/oname=deepagent-install-options.exe" "${DEEPAGENT_OPTIONS_HELPER}"
!macroend

Function un.onUninstSuccess
  ; NSIS upgrades uninstall the old package with /UPDATE. Preserve preferences
  ; on that path; only an explicit uninstall reverses owned HKCU changes.
  ClearErrors
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${If} ${Errors}
    ExecWait '"$INSTDIR\deepagent-install-options.exe" uninstall "$INSTDIR"' $0
    ${If} $0 != 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "DeepAgent Studio was removed, but its optional PATH/startup settings could not be cleaned. The ownership record was kept for repair."
      Return
    ${EndIf}
  ${EndIf}
  Delete "$INSTDIR\deepagent-install-options.exe"
  RMDir "$INSTDIR"
FunctionEnd
