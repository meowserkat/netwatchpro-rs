# NetWatch Pro (Rust): handoff

> Moved to `meowserkat/netwatchpro-rs`. The project is now the repository root; any `netwatchpro-rs/` paths and `claude-projects` references below are from before the move.

As of 2026-12-26, version **3.1.1**. Setup and use: [README.md](README.md). Building and releasing: [BUILDING.md](BUILDING.md).
PDQ: [PDQ_DEPLOY_GUIDE.md](PDQ_DEPLOY_GUIDE.md). Full history: [CHANGELOG.md](CHANGELOG.md).

## What it is

A Windows tray app that pings public and internal hosts, reads Cradlepoint GPS over UDP, and logs and alerts when
something drops. It runs on dispatch workstations next to CAD software and is deployed with PDQ.

## Architecture decisions

| Decision | Why |
|---|---|
| Rust with a hand-written Win32 UI; the Python version is retired | One small EXE with nothing to install on target PCs. Don't add to the Python code (old branch `add-netwatchpro`). |
| The core (config, ping engine, GPS, logging, zip) is separate from the Windows code | `cargo test` runs on any OS. The UI and installer need Windows. |
| The router sends GPS to the subnet broadcast address, UDP port 17335 | CAD reads the same port, and a unicast feed reaches only one program. A relay on a second port was considered and turned down. |
| The GPS socket sets `SO_REUSEADDR` and `SO_BROADCAST`, and never binds exclusively | Lets CAD share the port. CAD must also allow sharing, or whichever program starts second can't listen. |
| GPS is Online only while a valid position fix arrives | `$PCPTI` heartbeats keep coming without a fix, and once kept GPS "Online" forever. |
| Sentences are split on `..` as well as line breaks | The router joins `$GPRMC` and `$PCPTI` that way. It sends no GGA or GSV, so altitude and satellites stay blank. |
| "Only accept from IP" for GPS; blank accepts any sender | Stops other LAN devices faking a position. |
| Timing uses a monotonic clock | Windows clock corrections used to fake or hide outages. |
| v2.x `config.json` loads unchanged; `/S`, `/D=` and `/CONFIG=` stay | Existing PDQ packages depend on them. |
| Setup exits with code 2 if the EXE can't be replaced | PDQ used to report success on a failed upgrade. |
| Shortcuts are created for all users | PDQ runs as Local System, so they were invisible to everyone. |
| C runtime linked into the EXE (`.cargo/config.toml`) | A clean PC may lack `VCRUNTIME140.dll`. Setting `RUSTFLAGS` would override this. |
| mp3/aac play through Windows' own audio | No extra packages. AAC depends on each PC's codecs. |
| GitHub builds, tests and publishes the installer | Merging a new version number to `main` publishes it. The README download link always serves the newest. |

Known limits: the installer isn't code-signed, so Windows warns when it is opened. The SMTP password is stored in plain
text in `config.json`, so use a send-only mailbox.

## Current status

- 3.1.1 is on `main` and [released](https://github.com/meowserkat/claude-projects/releases/tag/netwatchpro-v3.1.1)
  (pull request 48). It only changes test data, so the program is the same as 3.1.0 (pull requests 13 and 15), which had
  all the fixes. There was no separate 3.0.1 release. These notes were added in pull request 49.
- **Tested on a GitHub Windows machine:** both build scripts, 39 unit tests, silent install, upgrade, uninstall, `/D=`,
  `/CONFIG=`, a locked EXE, and two programs sharing the GPS port.
- **Tested by you on 3.0.0:** the app's windows and general behaviour, and the installer build.
- **Tested by you on 3.1.1** (one PC, reported 2026-12-26): "works great", with the Cradlepoint section skipped.
  That covers clicking through the installer, the tray icon at logon, mp3/aac alerts and how the windows look.
- **Not tested since 3.0.0:** a real Cradlepoint with CAD running (none was available). Sending email and
  non-English Windows were optional checks and are not confirmed.
- The last dependency check (2026-12-21) found no security advisories.

## Next steps

1. Test Cradlepoint GPS and CAD together on one PC, trying both start orders
   (section 2 of [TEST-3.1.1.md](TEST-3.1.1.md)).
2. Then roll it out through PDQ, treating exit code 2 as a failed install.
3. Optional: move `embed-resource` from 2.5 to 3. In `build.rs`, `compile(...)` then needs `.manifest_optional().unwrap()`.
4. Optional: wrap or scroll long lines in the Live Log, which were cut off at the right edge in 3.0.0.
5. Optional: `build_installer.bat` now returns a correct exit code, so the workaround and its comment in
   `.github/workflows/netwatchpro-release.yml` can go.

## Making a change

1. Work on a branch. Run `cargo test`, then `build.bat` and `build_installer.bat` on Windows.
2. Raise `version` in `Cargo.toml` and in `assets/app.manifest`, add a `## [x.y.z]` section to `CHANGELOG.md` (keep all
   earlier ones), and update `README.md` where it matters.
3. Open a pull request. GitHub builds and tests the installer, and the run's Artifacts hold a copy to try.
4. Merge to publish. Merging without a new version number publishes nothing.
