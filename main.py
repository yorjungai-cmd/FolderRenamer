from __future__ import annotations

import sys
from pathlib import Path
from typing import TYPE_CHECKING

from config import AppConfig

if TYPE_CHECKING:
    from PyQt6.QtWidgets import QApplication


def resource_path(*parts: str) -> Path:
    base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
    return base.joinpath(*parts)


def set_application_icon(app: QApplication, icon_path: Path) -> bool:
    from PyQt6.QtGui import QIcon

    if not icon_path.is_file():
        return False

    icon = QIcon(str(icon_path))
    if icon.isNull():
        return False

    app.setWindowIcon(icon)
    return True


def run_shell_command(argv: list[str]) -> int | None:
    if len(argv) <= 1 or argv[1] != "--shell-rename":
        return None
    if len(argv) < 3:
        message = "Usage: FolderFileRenamer --shell-rename <file> [file ...]"
        print(message, file=sys.stderr)
        show_shell_error(message)
        return 2
    try:
        from core.shell_rename import shell_rename_paths

        for renamed in shell_rename_paths(argv[2:]):
            print(renamed)
        return 0
    except Exception as exc:
        message = str(exc)
        print(message, file=sys.stderr)
        show_shell_error(message)
        return 1


def show_shell_error(message: str) -> None:
    if sys.platform != "win32":
        return
    try:
        import ctypes

        ctypes.windll.user32.MessageBoxW(
            None,
            message,
            "Folder File Renamer",
            0x10,
        )
    except Exception:
        pass


def main():
    shell_exit = run_shell_command(sys.argv)
    if shell_exit is not None:
        sys.exit(shell_exit)

    from PyQt6.QtGui import QFontDatabase
    from PyQt6.QtWidgets import QApplication
    from ui.main_window import MainWindow

    app = QApplication(sys.argv)
    app.setApplicationName("FolderFileRenamer")
    set_application_icon(app, resource_path("resources", "icon.ico"))

    fonts_dir = resource_path("resources", "fonts")
    if fonts_dir.is_dir():
        for font_path in fonts_dir.iterdir():
            if font_path.suffix.lower() in (".ttf", ".otf"):
                QFontDatabase.addApplicationFont(str(font_path))

    qss = resource_path("resources", "styles.qss")
    if qss.is_file():
        app.setStyleSheet(qss.read_text(encoding="utf-8"))

    config = AppConfig.load()
    window = MainWindow(config)
    window.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()
