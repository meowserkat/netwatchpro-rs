; ============================================================
; NetWatch Pro - NSIS Installer Script
; ============================================================
;
; BUILD:
;   build_installer.bat              (recommended — auto-injects version)
;   makensis /DAPP_VERSION=3.0.0 NetWatchProInstaller.nsi
;
; SILENT INSTALL (PDQ Deploy / SCCM / command line):
;   NetWatchProSetup.exe /S
;   NetWatchProSetup.exe /S /D=C:\Tools\NetWatchPro
;   NetWatchProSetup.exe /S /CONFIG=\\server\share\netwatchpro_config.json
;
;   /S              - Silent mode (no UI, no prompts)
;   /D=<path>       - Override install directory (must be LAST argument, no quotes)
;   /CONFIG=<path>  - Path to a pre-built config.json to deploy alongside the EXE
;                     If omitted, a default config is generated on first app launch.
;
;   Exit code 0 = installed.  2 = not installed (Windows too old, a linked config\ or logs\
;   folder could not be removed, or NetWatchPro.exe could not be replaced); an existing
;   installation is left as it was.  3 = installed, but the /CONFIG= file was not applied.
;
; SILENT UNINSTALL:
;   "%ProgramFiles%\NetWatchPro\Uninstall.exe" /S
;
; ============================================================

Unicode True

; ── Version (injected by build_installer.bat, fallback if built manually) ─
!ifndef APP_VERSION
  !define APP_VERSION "3.0.0"
!endif

; ── Metadata ──────────────────────────────────────────────────────────────
!define APP_NAME       "NetWatch Pro"
!define APP_EXE        "NetWatchPro.exe"
!define APP_PUBLISHER  "NetWatch Pro"
!define REG_UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\NetWatchPro"
!define REG_APP_KEY    "Software\NetWatchPro"
!define SERVICE        "NetWatchProSvc"

; Windows tools are always called by full path: a bare name is looked up next to the setup EXE
; first, so a file planted in Downloads would run with administrator rights.
!define ICACLS         '"$SYSDIR\icacls.exe"'
!define SC             '"$SYSDIR\sc.exe"'
!define TASKKILL       '"$SYSDIR\taskkill.exe"'

; ── NSIS includes ─────────────────────────────────────────────────────────
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinVer.nsh"
!include "FileFunc.nsh"
!insertmacro GetSize

; ── GetParameters / GetOptions for parsing /CONFIG= command-line arg ──────
!insertmacro GetParameters
!insertmacro GetOptions

; ── General ───────────────────────────────────────────────────────────────
Name            "${APP_NAME} ${APP_VERSION}"
OutFile         "dist\NetWatchProSetup.exe"

!ifdef HAVE_ICO
  Icon          "assets\netwatchpro.ico"
  UninstallIcon "assets\netwatchpro.ico"
!endif

InstallDir        "$PROGRAMFILES64\NetWatchPro"
InstallDirRegKey  HKLM "${REG_APP_KEY}" "InstallPath"
RequestExecutionLevel admin
ShowInstDetails   show
ShowUnInstDetails show
SetCompressor     lzma

; ── MUI settings (pages hidden automatically in silent mode) ───────────────
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to ${APP_NAME} Setup"
!define MUI_WELCOMEPAGE_TEXT \
    "This will install ${APP_NAME} ${APP_VERSION} on your computer.\
$\r$\n$\r$\n\
NetWatch Pro monitors your internet connection, public IP,\
$\r$\nlatency, and internal network hosts.$\r$\n\
$\r$\nFor silent deployment use: NetWatchProSetup.exe /S\
$\r$\nWith predefined config:   /CONFIG=\\server\share\config.json\
$\r$\n$\r$\nClick Next to continue."

!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchApp
!define MUI_FINISHPAGE_RUN_TEXT     "Launch ${APP_NAME} now"
!define MUI_FINISHPAGE_LINK         "Open install folder"
!define MUI_FINISHPAGE_LINK_LOCATION "$INSTDIR"

; ── Pages (MUI skips these automatically with /S) ─────────────────────────
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; ══════════════════════════════════════════════════════════════════════════
; Variables
; ══════════════════════════════════════════════════════════════════════════
Var ConfigSourcePath   ; path passed via /CONFIG= (empty if not supplied)
Var ServiceWasRunning  ; 1 = the optional Windows service was running and must be started again

; Stop the service that 3.1 and older could install (NSSM would restart the app right away),
; then any copy still running.
!macro StopApp
    StrCpy $ServiceWasRunning 0
    nsExec::Exec '${SC} stop ${SERVICE}'
    Pop $R2
    ${If} $R2 == 0
        StrCpy $ServiceWasRunning 1
        ${For} $R3 1 15
            Sleep 1000
            nsExec::Exec '"$SYSDIR\cmd.exe" /c ""$SYSDIR\sc.exe" query ${SERVICE} | "$SYSDIR\find.exe" "STOPPED""'
            Pop $R2
            ${If} $R2 == 0
                ${ExitFor}
            ${EndIf}
        ${Next}
    ${EndIf}
    nsExec::ExecToLog '${TASKKILL} /IM "${APP_EXE}" /F'
    Pop $R2
    ${If} $R2 == 0
        Sleep 800
    ${EndIf}
!macroend

!macro StartServiceAgain
    ${If} $ServiceWasRunning == 1
        nsExec::ExecToLog '${SC} start ${SERVICE}'
        Pop $R2
    ${EndIf}
!macroend

; Users can write inside config\ and logs\, so one of them can turn either into a link to another
; folder.  Granting rights or copying there would then act on that folder.  A plain RMDir removes
; only the link.
!macro RemoveLink DIR
    ClearErrors
    ${GetFileAttributes} "${DIR}" "REPARSE_POINT" $R7
    ${IfNot} ${Errors}
    ${AndIf} $R7 == 1
        ClearErrors
        RMDir "${DIR}"
        ${If} ${Errors}
            !insertmacro StartServiceAgain
            SetErrorLevel 2
            Abort "${DIR} is a link and could not be removed."
        ${EndIf}
    ${EndIf}
!macroend

!macro DeleteShortcuts
    Delete "$DESKTOP\${APP_NAME}.lnk"
    Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
    Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
    RMDir  "$SMPROGRAMS\${APP_NAME}"
!macroend

; ══════════════════════════════════════════════════════════════════════════
; INSTALLER SECTION
; ══════════════════════════════════════════════════════════════════════════
Section "NetWatch Pro" SecMain
    SectionIn RO

    ; ── Lock down a custom install folder ─────────────────────────────────
    ;    Program Files is protected by Windows.  A folder such as C:\Tools is not: any user
    ;    could swap the EXE that others (or the service, with full rights) then run.  Only done
    ;    for a folder that is ours: new, or named NetWatchPro.
    StrCpy $R4 0
    ${IfNot} ${FileExists} "$INSTDIR\*.*"
        StrCpy $R4 1
    ${EndIf}
    ${GetFileName} "$INSTDIR" $R5
    ${If} $R5 == "NetWatchPro"
        StrCpy $R4 1
    ${EndIf}
    StrLen $R5 "$PROGRAMFILES64\"
    StrCpy $R5 "$INSTDIR" $R5
    ${If} $R5 == "$PROGRAMFILES64\"
        StrCpy $R4 0
    ${EndIf}

    SetOutPath "$INSTDIR"
    ${If} $R4 == 1
        ; *S-1-5-18 = SYSTEM, *S-1-5-32-544 = Administrators, *S-1-5-32-545 = Users.
        ; Group names are translated on non-English Windows; these IDs are not.
        nsExec::ExecToLog '${ICACLS} "$INSTDIR" /setowner *S-1-5-32-544 /Q'
        Pop $R2
        nsExec::ExecToLog '${ICACLS} "$INSTDIR" /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-32-545:(OI)(CI)RX /Q'
        Pop $R2
    ${EndIf}

    ; ── Install application EXE ───────────────────────────────────────────
    !insertmacro StopApp
    StrCpy $R6 0
    install_exe:
    ClearErrors
    SetOverwrite try
    File "dist\${APP_EXE}"
    SetOverwrite on
    ${If} ${Errors}
        IntOp $R6 $R6 + 1
        ${If} $R6 < 10          ; an antivirus scan may hold the old file for a moment
            Sleep 1000
            Goto install_exe
        ${EndIf}
        MessageBox MB_RETRYCANCEL|MB_ICONSTOP \
            "Could not replace $INSTDIR\${APP_EXE}.$\r$\n$\r$\nClose ${APP_NAME} for every user on this PC, then try again." \
            /SD IDCANCEL IDRETRY install_exe
        !insertmacro StartServiceAgain
        SetErrorLevel 2
        Abort "Could not replace ${APP_EXE}. The installed version was left as it was."
    ${EndIf}
    !ifdef HAVE_ICO
      File "assets\netwatchpro.ico"
    !endif

    ; ── Create config\ and logs\ with user MODIFY permission (not Full Control: ─
    ;    Full Control would also let any user change the folder ACL / take ownership).
    ;    No /T: files inside inherit this anyway, and /T would follow a link that a user
    ;    placed in there and open up whatever it points to.
    !insertmacro RemoveLink "$INSTDIR\config"
    !insertmacro RemoveLink "$INSTDIR\logs"
    CreateDirectory "$INSTDIR\config"
    CreateDirectory "$INSTDIR\logs"
    nsExec::ExecToLog '${ICACLS} "$INSTDIR\config" /grant *S-1-5-32-545:(OI)(CI)M /L /Q'
    Pop $R2
    nsExec::ExecToLog '${ICACLS} "$INSTDIR\logs" /grant *S-1-5-32-545:(OI)(CI)M /L /Q'
    Pop $R2

    ; ── Deploy predefined config.json if /CONFIG= was supplied ────────────
    ;
    ; If $ConfigSourcePath is set AND the file exists, copy it into
    ; config\config.json.  The app will use this on first (and every) launch
    ; instead of auto-generating defaults.
    ;
    ; Silent deployments that don't supply /CONFIG= will get the app default
    ; (gateway auto-detect, standard public targets, etc.)
    ;
    ${If} $ConfigSourcePath != ""
        ${If} ${FileExists} "$ConfigSourcePath"
            ClearErrors
            CopyFiles /SILENT "$ConfigSourcePath" "$INSTDIR\config\config.json"
            ${If} ${Errors}
                ; Non-fatal — log and continue, app will generate its own default
                DetailPrint "WARNING: Could not copy config from $ConfigSourcePath"
                DetailPrint "         App will generate default config on first run."
                SetErrorLevel 3
            ${Else}
                DetailPrint "Deployed config.json from: $ConfigSourcePath"
            ${EndIf}
        ${Else}
            DetailPrint "WARNING: /CONFIG= path not found: $ConfigSourcePath"
            DetailPrint "         App will generate default config on first run."
            SetErrorLevel 3
        ${EndIf}
    ${EndIf}

    ; ── Registry: install path (read by app at runtime) ───────────────────
    WriteRegStr HKLM "${REG_APP_KEY}" "InstallPath" "$INSTDIR"
    WriteRegStr HKLM "${REG_APP_KEY}" "Version"     "${APP_VERSION}"
    WriteRegStr HKLM "${REG_APP_KEY}" "Executable"  "$INSTDIR\${APP_EXE}"

    ; ── Add/Remove Programs (Programs and Features / Apps & Features) ──────
    WriteRegStr   HKLM "${REG_UNINST_KEY}" "DisplayName"     "${APP_NAME}"
    !ifdef HAVE_ICO
      WriteRegStr HKLM "${REG_UNINST_KEY}" "DisplayIcon"     '"$INSTDIR\netwatchpro.ico"'
    !else
      WriteRegStr HKLM "${REG_UNINST_KEY}" "DisplayIcon"     '"$INSTDIR\${APP_EXE}",0'
    !endif
    WriteRegStr   HKLM "${REG_UNINST_KEY}" "DisplayVersion"       "${APP_VERSION}"
    WriteRegStr   HKLM "${REG_UNINST_KEY}" "Publisher"            "${APP_PUBLISHER}"
    WriteRegStr   HKLM "${REG_UNINST_KEY}" "InstallLocation"      "$INSTDIR"
    WriteRegStr   HKLM "${REG_UNINST_KEY}" "UninstallString"      '"$INSTDIR\Uninstall.exe"'
    WriteRegStr   HKLM "${REG_UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKLM "${REG_UNINST_KEY}" "NoModify"             1
    WriteRegDWORD HKLM "${REG_UNINST_KEY}" "NoRepair"             1

    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    IntFmt $0 "0x%08X" $0
    WriteRegDWORD HKLM "${REG_UNINST_KEY}" "EstimatedSize" "$0"

    ; ── Uninstaller ───────────────────────────────────────────────────────
    WriteUninstaller "$INSTDIR\Uninstall.exe"

    ; ── Shortcuts for every user ──────────────────────────────────────────
    ;    Versions before 3.1 made them for the installing account only, which is Local System
    ;    under PDQ Deploy, so nobody saw them.  Remove those first.
    !insertmacro DeleteShortcuts
    SetShellVarContext all
    CreateShortcut \
        "$DESKTOP\${APP_NAME}.lnk" \
        "$INSTDIR\${APP_EXE}" \
        "" "$INSTDIR\${APP_EXE}" \
        0 SW_SHOWNORMAL "" \
        "${APP_NAME} – Internet Monitor"

    ; ── Start Menu ────────────────────────────────────────────────────────
    CreateDirectory "$SMPROGRAMS\${APP_NAME}"
    CreateShortcut \
        "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" \
        "$INSTDIR\${APP_EXE}" \
        "" "$INSTDIR\${APP_EXE}" \
        0 SW_SHOWNORMAL "" \
        "${APP_NAME} – Internet Monitor"
    CreateShortcut \
        "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" \
        "$INSTDIR\Uninstall.exe"

    ; The service ran the app where nobody could see it, so it is no longer offered.
    nsExec::Exec '${SC} delete ${SERVICE}'
    Pop $R2

SectionEnd

; Setup runs as administrator; Explorer starts the app with the user's normal rights.
Function LaunchApp
    Exec '"$WINDIR\explorer.exe" "$INSTDIR\${APP_EXE}"'
FunctionEnd

; ══════════════════════════════════════════════════════════════════════════
; UNINSTALLER — fully silent when run with /S
; ══════════════════════════════════════════════════════════════════════════
Section "Uninstall"

    !insertmacro StopApp
    nsExec::ExecToLog '${SC} delete ${SERVICE}'
    Pop $R2

    ; Remove autostart entry if the app set one
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "NetWatchPro"

    ; Remove files
    Delete "$INSTDIR\${APP_EXE}"
    Delete "$INSTDIR\netwatchpro.ico"
    Delete "$INSTDIR\Uninstall.exe"

    ; ── Data removal: silent uninstall keeps data, interactive asks ───────
    ;
    ; When run silently (/S) — e.g. from PDQ during a redeploy or upgrade —
    ; config and logs are preserved so user settings survive a reinstall.
    ; When run interactively, the user is asked.
    ;
    IfSilent silent_uninstall interactive_uninstall

    interactive_uninstall:
        MessageBox MB_YESNO|MB_ICONQUESTION \
            "Remove configuration and log files?$\r$\n$\r$\n\
$INSTDIR\config$\r$\n\
$INSTDIR\logs$\r$\n$\r$\n\
Choose No to keep your settings and logs." \
            IDNO skip_userdata
            RMDir /r "$INSTDIR\config"
            RMDir /r "$INSTDIR\logs"
        skip_userdata:
        Goto cleanup_done

    silent_uninstall:
        ; Silent: preserve config and logs (safe for PDQ upgrade workflows)
        DetailPrint "Silent uninstall: preserving config\ and logs\ folders."
        Goto cleanup_done

    cleanup_done:

    RMDir "$INSTDIR"

    !insertmacro DeleteShortcuts     ; per-user ones from versions before 3.1
    SetShellVarContext all
    !insertmacro DeleteShortcuts

    DeleteRegKey HKLM "${REG_APP_KEY}"
    DeleteRegKey HKLM "${REG_UNINST_KEY}"

SectionEnd

; ══════════════════════════════════════════════════════════════════════════
; .onInit — version detection, /CONFIG= parsing, silent-mode handling
; ══════════════════════════════════════════════════════════════════════════
Function .onInit

    ; ── Parse command-line arguments ──────────────────────────────────────
    ;
    ; Read the full command line and extract /CONFIG=<path> if present.
    ; NSIS handles /S and /D= natively; we only need to handle /CONFIG=.
    ;
    ${GetParameters} $R0          ; $R0 = everything after the EXE name

    ClearErrors
    ${GetOptions} $R0 "/CONFIG=" $ConfigSourcePath
    ${If} ${Errors}
        StrCpy $ConfigSourcePath ""   ; /CONFIG= not supplied — that's fine
    ${EndIf}

    ; ── Windows 10 minimum ────────────────────────────────────────────────
    ${IfNot} ${AtLeastWin10}
        MessageBox MB_OK|MB_ICONSTOP \
            "${APP_NAME} requires Windows 10 or newer." /SD IDOK
        SetErrorLevel 2
        Abort
    ${EndIf}

    ; ── Existing installation check ───────────────────────────────────────
    ;
    ; $0 = installed version (empty = not installed)
    ; $1 = installed path
    ;
    ReadRegStr $0 HKLM "${REG_UNINST_KEY}" "DisplayVersion"
    ReadRegStr $1 HKLM "${REG_APP_KEY}"    "InstallPath"

    ${If} $0 != ""

        ; ── Silent mode: always upgrade without prompting ─────────────────
        IfSilent silent_upgrade interactive_check

        silent_upgrade:
            ; No dialog in silent mode.  The running copy is closed when files are replaced.
            Goto init_done

        interactive_check:
            ; ── Same version ──────────────────────────────────────────────
            ${If} $0 == "${APP_VERSION}"
                MessageBox MB_YESNO|MB_ICONQUESTION \
                    "${APP_NAME} ${APP_VERSION} is already installed.$\r$\n$\r$\n\
Installed location:$\r$\n  $1$\r$\n$\r$\n\
Do you want to reinstall / repair this version?" \
                    IDYES do_reinstall
                Abort
                do_reinstall:
                Goto init_done

            ; ── Different version: offer upgrade ──────────────────────────
            ${Else}
                MessageBox MB_YESNO|MB_ICONQUESTION \
                    "A previous version of ${APP_NAME} is installed.$\r$\n$\r$\n\
  Installed version:  $0$\r$\n\
  This installer:        ${APP_VERSION}$\r$\n$\r$\n\
  Installed location:$\r$\n  $1$\r$\n$\r$\n\
Click Yes to upgrade to version ${APP_VERSION}.$\r$\n\
Click No to cancel." \
                    IDYES do_upgrade
                Abort
                do_upgrade:
                Goto init_done
            ${EndIf}

    ${EndIf}

    init_done:

FunctionEnd
