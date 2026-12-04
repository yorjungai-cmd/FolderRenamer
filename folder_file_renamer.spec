# folder_file_renamer.spec

block_cipher = None
a = Analysis(
    ["main.py"],
    pathex=["."],
    binaries=[],
    datas=[
        ("resources/icon.ico", "resources"),
        ("resources/styles.qss", "resources"),
        ("resources/fonts/Inter-Regular.ttf", "resources/fonts"),
        ("resources/fonts/Inter-Medium.ttf", "resources/fonts"),
        ("resources/fonts/Inter-SemiBold.ttf", "resources/fonts"),
        ("resources/fonts/Inter-Bold.ttf", "resources/fonts"),
    ],
    hiddenimports=[
        "PyQt6.QtCore", "PyQt6.QtWidgets", "PyQt6.QtGui",
        "httpx", "emoji", "unicodedata",
    ],
    hookspath=[],
    runtime_hooks=[],
    excludes=[],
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
    exclude_binaries=False,
    name="FolderFileRenamer",
    debug=False,
    strip=False,
    upx=False,
    console=False,
    icon="resources/icon.ico",
)
