# NetWatchPro.spec
# Advanced PyInstaller spec — use this if build.bat defaults don't work,
# or if you want to add a custom icon (.ico file).
#
# To use:
#   pyinstaller NetWatchPro.spec
#
# To add a custom icon, place an .ico file next to this spec and set:
#   icon='NetWatchPro.ico'

block_cipher = None

a = Analysis(
    ['NetWatchPro.py'],
    pathex=[],
    binaries=[],
    datas=[],
    hiddenimports=[
        'pystray._win32',
        'PIL._tkinter_finder',
        'PIL.Image',
        'PIL.ImageDraw',
        'PIL.ImageFont',
        'ping3',
        'requests',
        'requests.adapters',
        'requests.auth',
        'urllib3',
        'certifi',
        'charset_normalizer',
        'idna',
        'win32api',
        'win32con',
        'win32gui',
        'win32com',
        'winsound',
        'winreg',
        'logging.handlers',
        'tkinter',
        'tkinter.ttk',
        'tkinter.messagebox',
        'tkinter.scrolledtext',
        'tkinter.filedialog',
    ],
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=[
        'matplotlib', 'numpy', 'scipy', 'pandas',
        'PyQt5', 'PyQt6', 'wx',
        'test', 'unittest',
    ],
    win_no_prefer_redirects=False,
    win_private_assemblies=False,
    cipher=block_cipher,
    noarchive=False,
)

pyz = PYZ(a.pure, a.zipped_data, cipher=block_cipher)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.zipfiles,
    a.datas,
    [],
    name='NetWatchPro',
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=True,           # Set to False if UPX is not installed
    upx_exclude=[],
    runtime_tmpdir=None,
    console=False,      # False = no console window (equivalent to --windowed)
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
    # icon='NetWatchPro.ico',   # uncomment and set path to add a custom icon
)
