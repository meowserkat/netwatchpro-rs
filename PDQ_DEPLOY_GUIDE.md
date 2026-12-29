# NetWatch Pro 3.x – PDQ Deploy Guide

The installer switches, `/CONFIG=` handling, upgrade-in-place and config/log preservation on
silent uninstall work as in v2.x.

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

4. Exit code 0 means installed. Exit code 2 means nothing was installed (Windows older than 10,
   `NetWatchPro.exe` stayed locked for 10 seconds, or a linked `config\` or `logs\` folder could not
   be removed), so PDQ shows the deployment as failed. Exit code 3 means installed, but the
   `/CONFIG=` file was not applied: check that Local System can read the share.
5. Desktop and Start Menu shortcuts are created for all users of the PC.
6. With `/D=`, a folder outside Program Files is locked down so that only administrators can
   change the program. This applies when the folder is new or is named `NetWatchPro`.

## Upgrades and restarts

A silent install closes a running NetWatch Pro and does **not** start it again. Monitoring stays off
until someone opens it or logs on with **Launch on Windows login** ticked. Deploy before a restart or
shift change, or tell the operator to open it afterwards.

Version 3.2.0 removes the optional Windows service. Upgrading deletes it, so a PC that relied on it
needs **Launch on Windows login** ticked instead.

No Python or other prerequisite is needed on target machines.
