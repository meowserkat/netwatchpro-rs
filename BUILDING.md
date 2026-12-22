# Building and releasing NetWatch Pro

You only need this to change the program. To use it, get the installer from the
[README](README.md).

## Release a new version

1. Change `version` in `Cargo.toml`.
2. Add a `## [x.y.z] – summary` section to `CHANGELOG.md`. It becomes the release notes.
3. Open a pull request. GitHub builds the installer, then installs, runs, upgrades and
   uninstalls it on a clean Windows machine. The installer it built is on the run's page under
   **Artifacts**, so you can try it before merging.
4. Merge. A few minutes later the new installer is published and the README's download link
   serves it.

Merging without a new version number publishes nothing. The steps are in
[netwatchpro-release.yml](../.github/workflows/netwatchpro-release.yml).

## Build on your own PC

| Tool | Notes |
|---|---|
| Rust (stable, MSVC toolchain) | https://rustup.rs. Choose the `x86_64-pc-windows-msvc` toolchain |
| Visual Studio Build Tools | Workload "Desktop development with C++" (provides the linker and `rc.exe`) |
| Internet access | The first `cargo build` downloads crates (`native-tls`, `lettre`, `embed-resource`) |
| NSIS 3.x | Only for the installer: https://nsis.sourceforge.io |
| Python 3 | Optional; only `get_version.py` uses it, and `build_installer.bat` does not need it |

From this folder, run:

```
build.bat
build_installer.bat
```

`build.bat` runs `cargo build --release` and copies the result to `dist\NetWatchPro.exe`.
`build_installer.bat` reads the version from `Cargo.toml`, finds `makensis.exe`, and writes
`dist\NetWatchProSetup.exe`.

If the build complains about `link.exe` or `rc.exe`, install the C++ Build Tools workload.

Build without TLS (no public-IP lookup, no e-mail submission; UNC submission still works):

```
cargo build --release --no-default-features
```

`Cargo.lock` pins the exact dependency versions, so every build uses the same ones. Update them
on purpose with `cargo update`.

## Project layout

| Path | Purpose |
|---|---|
| `src/json.rs`, `config.rs` | JSON parser/writer, config load, sanitise, atomic save |
| `src/engine.rs`, `ping.rs` | Parallel ping engine, ICMP via `IcmpSendEcho` |
| `src/gps.rs` | NMEA-over-UDP listener |
| `src/logging.rs`, `submit.rs`, `zip.rs` | Logs, syslog, Submit Logs |
| `src/win32.rs`, `src/ui/` | Win32 bindings and the UI (Windows only) |
| `assets/` | Icon, manifest (Common Controls v6, per-monitor DPI), resource script |
| `ci/test_installer.ps1` | Installer test that GitHub runs before each release |
| `build.rs`, `build.bat`, `build_installer.bat`, `NetWatchProInstaller.nsi` | Build and packaging |

The core is platform-neutral: `cargo test` runs the unit tests on any OS.
