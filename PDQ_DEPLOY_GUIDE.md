# NetWatch Pro 3.0 – PDQ Deploy Guide

Identical to v2.x: the installer switches, `/CONFIG=` handling, upgrade-in-place and
config/log preservation on silent uninstall are unchanged.

| Goal | Command |
|---|---|
| Silent install | `NetWatchProSetup.exe /S` |
| Custom path | `NetWatchProSetup.exe /S /D=C:\Tools\NetWatchPro` |
| Predefined config | `NetWatchProSetup.exe /S /CONFIG=\\server\share\netwatchpro_config.json` |
| Silent uninstall | `"%ProgramFiles%\NetWatchPro\Uninstall.exe" /S` |

1. New PDQ package → Install step → file `NetWatchProSetup.exe`, parameters `/S`
   (add `/CONFIG=...` for managed targets; start from `deploy_config.json`).
2. Run as Local System / admin.
3. Silent install over an older version (including Python 2.x builds) upgrades in place;
   the same `NetWatchPro.exe` name and registry keys are used, and `config\config.json` is kept.

No Python or other prerequisite is needed on target machines.
