; Tauri 管理安装和卸载的文件清单。这里只检查安装根目录，不删用户资料。
!macro NSIS_HOOK_POSTINSTALL
  IfFileExists "$INSTDIR\zvec_c_api.dll" 0 win01_missing_runtime
  IfFileExists "$INSTDIR\win-01-dependencies.json" win01_runtime_ok 0
  win01_missing_runtime:
    MessageBox MB_OK|MB_ICONSTOP "安装目录缺少运行库或依赖清单，请重新安装完整的 x64 安装包。" /SD IDOK
    SetErrorLevel 2
    Quit
  win01_runtime_ok:
!macroend
