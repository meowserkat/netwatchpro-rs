"""Helper used by build_installer.bat to extract the version from Cargo.toml."""
import re, sys
try:
    src = open("Cargo.toml", encoding="utf-8").read()
    pkg = src.split("[package]", 1)[1].split("\n[", 1)[0]
    m = re.search(r'^\s*version\s*=\s*"([^"]+)"', pkg, re.M)
    if m:
        print(m.group(1))
        sys.exit(0)
except Exception:
    pass
sys.exit(1)
