"""Helper used by build_installer.bat to extract the VERSION string."""
import re, sys
try:
    src = open("NetWatchPro.py", encoding="utf-8").read()
    m   = re.search(r'VERSION\s*=\s*"([^"]+)"', src)
    if m:
        print(m.group(1))
        sys.exit(0)
except Exception:
    pass
sys.exit(1)
