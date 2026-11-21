# NetWatch Pro – silent launcher (no console window)
# Double-click this file, or run with pythonw.exe, to start without a cmd window.
import runpy, pathlib, sys
sys.path.insert(0, str(pathlib.Path(__file__).parent))
runpy.run_module("NetWatchPro", run_name="__main__", alter_sys=True)
