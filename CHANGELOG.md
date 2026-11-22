# NetWatch Pro – Changelog

## [3.0.0] – Rust rewrite

Full port of v2.8.1 to Rust. Feature parity, including all v2.8.1 security fixes
(SMTP TLS verification, header-injection stripping, GPS source allow-list, password-free
export, validated public IP, absolute System32 tool paths, Modify-only ACLs).

### Changed
- Single native EXE, no Python/PyInstaller; UI is raw Win32/GDI (no tkinter, pystray, Pillow).
- Config format, file locations and installer switches are unchanged.
- **Sound picker:** a custom `wav` path is kept only when the preset is
  "Custom audio file". v2.8.1 could keep a stale path and play it under another preset.
- ICMP latency has 1 ms resolution (`IcmpSendEcho`); sub-millisecond replies show 0.5 ms.
- Submit Logs zip uses stored (uncompressed) entries.
- Settings dialog uses native light-theme controls; the main window stays dark.
- Panics are written to the log before the process exits.

### Notes
- Not yet exercised on Windows at release time: build and smoke-test before deploying.
