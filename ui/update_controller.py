import os
from PyQt6.QtCore import QObject, Qt, QUrl
from PyQt6.QtGui import QDesktopServices
from PyQt6.QtWidgets import QMessageBox, QProgressDialog, QPushButton, QMainWindow

from app_metadata import APP_VERSION
from core.update_checker import UpdateInfo
from workers.update_worker import UpdateCheckWorker, UpdateDownloadWorker


class UpdateController(QObject):
    """Coordinates update checks, prompts, and verified downloads for MainWindow."""

    def __init__(self, window: QMainWindow, trigger_button: QPushButton):
        super().__init__(window)
        self._window = window
        self._trigger_button = trigger_button
        self._worker: UpdateCheckWorker | UpdateDownloadWorker | None = None
        self._progress: QProgressDialog | None = None

    def check_for_updates(self, manual: bool) -> None:
        if self._worker and self._worker.isRunning():
            if manual:
                QMessageBox.information(
                    self._window, "Updates", "An update operation is already running."
                )
            return
        if manual:
            self._window.statusBar().showMessage("Checking for updates...")
        self._trigger_button.setEnabled(False)
        worker = UpdateCheckWorker(parent=self)
        worker.update_checked.connect(lambda info, m=manual: self._on_checked(info, m))
        worker.update_error.connect(lambda message, m=manual: self._on_error(message, m))
        worker.finished.connect(lambda: self._trigger_button.setEnabled(True))
        worker.finished.connect(lambda w=worker: self._clear_worker(w))
        self._worker = worker
        worker.start()

    def shutdown(self, timeout_ms: int = 2000) -> None:
        worker = self._worker
        if worker and worker.isRunning():
            worker.cancel()
            worker.wait(timeout_ms)
        if self._progress:
            self._progress.close()
            self._progress = None

    def _clear_worker(self, worker) -> None:
        if self._worker is worker:
            self._worker = None

    def _on_error(self, message: str, manual: bool) -> None:
        self._window.statusBar().clearMessage()
        if manual:
            QMessageBox.warning(self._window, "Update Check Failed", message)

    def _on_checked(self, info: UpdateInfo, manual: bool) -> None:
        self._window.statusBar().clearMessage()
        if not info.update_available:
            if manual:
                QMessageBox.information(
                    self._window,
                    "No Updates",
                    info.message or f"Version {APP_VERSION} is the latest version.",
                )
            return
        self._prompt_for_update(info)

    def _prompt_for_update(self, info: UpdateInfo) -> None:
        box = QMessageBox(self._window)
        box.setWindowTitle("Update Available")
        box.setIcon(QMessageBox.Icon.Information)
        box.setText(f"Folder File Renamer {info.latest_version} is available.")
        box.setInformativeText(
            f"You are running {info.current_version}. Download the verified update now?"
        )
        if info.notes:
            box.setDetailedText(info.notes[:4000])
        download_btn = box.addButton("Download", QMessageBox.ButtonRole.AcceptRole)
        release_btn = box.addButton("Open Release", QMessageBox.ButtonRole.ActionRole)
        box.addButton("Later", QMessageBox.ButtonRole.RejectRole)
        box.exec()
        clicked = box.clickedButton()
        if clicked is download_btn:
            self._start_download(info)
        elif clicked is release_btn and info.release_url:
            QDesktopServices.openUrl(QUrl(info.release_url))

    def _start_download(self, info: UpdateInfo) -> None:
        if self._worker and self._worker.isRunning():
            QMessageBox.information(
                self._window, "Updates", "An update operation is already running."
            )
            return
        progress = QProgressDialog(
            "Downloading update...", "Cancel", 0, max(info.asset_size, 1), self._window
        )
        progress.setWindowTitle("Downloading Update")
        progress.setWindowModality(Qt.WindowModality.WindowModal)
        progress.setAutoClose(False)
        progress.setAutoReset(False)
        self._progress = progress

        worker = UpdateDownloadWorker(info, parent=self)
        progress.canceled.connect(worker.cancel)
        worker.download_progress.connect(self._on_download_progress)
        worker.download_finished.connect(self._on_download_finished)
        worker.download_error.connect(self._on_download_error)
        worker.finished.connect(lambda w=worker: self._clear_worker(w))
        worker.finished.connect(self._close_progress)
        self._worker = worker
        progress.show()
        worker.start()

    def _close_progress(self) -> None:
        if self._progress:
            self._progress.close()
            self._progress = None

    def _on_download_progress(self, current: int, total: int) -> None:
        if not self._progress:
            return
        if total > 0 and self._progress.maximum() != total:
            self._progress.setMaximum(total)
        self._progress.setValue(current)

    def _on_download_finished(self, path: str) -> None:
        self._close_progress()
        folder = os.path.dirname(path)
        QDesktopServices.openUrl(QUrl.fromLocalFile(folder))
        QMessageBox.information(
            self._window,
            "Update Ready",
            "The update was downloaded and verified.\n\n"
            "Close Folder File Renamer, then run the downloaded EXE or replace your current copy.",
        )

    def _on_download_error(self, message: str) -> None:
        self._close_progress()
        QMessageBox.warning(self._window, "Update Download Failed", message)
