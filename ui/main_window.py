import os
from datetime import datetime
from pathlib import Path
from PyQt6.QtWidgets import (
    QMainWindow, QWidget, QVBoxLayout, QHBoxLayout,
    QSplitter, QPushButton, QFileDialog, QMessageBox, QStyle
)
from PyQt6.QtCore import Qt, QTimer
from app_metadata import APP_VERSION
from config import AppConfig
from core.filename_parser import parse_filename, collect_japanese, reconstruct
from core.sanitizer import sanitize
from core.filename_audit import audit_paths
from core.rename_engine import (
    check_conflicts, check_filesystem_conflicts, check_missing_sources,
    apply_renames, safe_filename_length
)
from core.session_store import save_session
from api.deepl_provider import DeepLProvider
from api.openrouter_provider import OpenRouterProvider
from workers.scan_worker import ScanWorker
from workers.translation_worker import TranslationWorker, TranslationJob
from ui.file_queue_panel import FileQueuePanel
from ui.preview_panel import PreviewPanel, validate_manual_filename
from ui.progress_bar_widget import ProgressBarWidget
from ui.settings_dialog import SettingsDialog
from ui.history_dialog import HistoryDialog
from ui.update_controller import UpdateController


class MainWindow(QMainWindow):
    def __init__(self, config: AppConfig):
        super().__init__()
        self.config = config
        self._scan_workers: list = []
        self._translation_worker: TranslationWorker | None = None
        self._retry_workers: list = []
        self._retrying_paths: set[str] = set()
        self._result_count: int = 0
        self._preview_mode: str = ""  # "" | "translate" | "issues"
        self.setWindowTitle(f"Folder File Renamer v{APP_VERSION}")
        available = self.screen().availableGeometry()
        frame_margin = self.style().pixelMetric(QStyle.PixelMetric.PM_TitleBarHeight) + 16
        width = max(1, available.width() - 16)
        height = max(1, available.height() - frame_margin)
        self.setMinimumSize(min(1000, width), min(600, height))
        self.resize(min(1280, width), min(720, height))
        self.setAcceptDrops(True)
        self._build_ui()
        self._update_controller = UpdateController(self, self.btn_updates)
        self._connect_signals()
        if self.config.check_updates_on_startup:
            QTimer.singleShot(1500, self._check_updates_on_startup)

    def _build_ui(self):
        root = QWidget()
        self.setCentralWidget(root)
        vbox = QVBoxLayout(root)
        vbox.setContentsMargins(0, 0, 0, 0)
        vbox.setSpacing(0)
        vbox.addWidget(self._build_toolbar())
        self.splitter = QSplitter(Qt.Orientation.Horizontal)
        self.file_queue = FileQueuePanel(self.config)
        self.preview = PreviewPanel(self.config)
        self.splitter.addWidget(self.file_queue)
        self.splitter.addWidget(self.preview)
        self.splitter.setSizes([300, 980])
        vbox.addWidget(self.splitter, stretch=1)
        self.progress_bar = ProgressBarWidget()
        vbox.addWidget(self.progress_bar)

    def _build_toolbar(self) -> QWidget:
        bar = QWidget()
        bar.setObjectName("toolbar")
        h = QHBoxLayout(bar)
        h.setContentsMargins(12, 8, 12, 8)
        h.setSpacing(8)
        self.btn_add_folder = QPushButton("+ Add Folder")
        self.btn_add_folder.setObjectName("btn-primary")
        self.btn_add_folder.setToolTip("Add all supported files from a folder (or drag & drop anywhere)")
        self.btn_add_files = QPushButton("+ Add Files")
        self.btn_add_files.setToolTip("Select one or more files to add to the queue")
        self.btn_clear = QPushButton("✕ Clear")
        self.btn_clear.setObjectName("btn-danger")
        self.btn_clear.setToolTip("Stop active tasks and clear the queue and preview")
        self.btn_scan_issues = QPushButton("⚠ Scan Issues")
        self.btn_scan_issues.setObjectName("btn-warning")
        self.btn_scan_issues.setToolTip("Audit queued filenames for Windows safety problems and preview fixes")
        self.btn_quick_fix = QPushButton("✓ Quick Fix")
        self.btn_quick_fix.setObjectName("btn-success")
        self.btn_quick_fix.setToolTip("Scan for filename issues and apply safe fixes after confirmation")
        h.addWidget(self.btn_add_folder)
        h.addWidget(self.btn_add_files)
        h.addWidget(self.btn_scan_issues)
        h.addWidget(self.btn_quick_fix)
        h.addWidget(self.btn_clear)
        h.addStretch()
        self.btn_translate = QPushButton("▶ Translate All")
        self.btn_translate.setObjectName("btn-success")
        self.btn_translate.setToolTip("Translate all pending Japanese filenames using the configured provider")
        self.btn_settings = QPushButton("⚙  Settings")
        self.btn_history = QPushButton("🕒  History")
        self.btn_updates = QPushButton("↻  Updates")
        h.addWidget(self.btn_translate)
        h.addWidget(self.btn_updates)
        h.addWidget(self.btn_settings)
        h.addWidget(self.btn_history)
        return bar

    def _connect_signals(self):
        self.btn_add_folder.clicked.connect(self._on_add_folder)
        self.btn_add_files.clicked.connect(self._on_add_files)
        self.btn_clear.clicked.connect(self._on_clear)
        self.btn_scan_issues.clicked.connect(self._on_scan_filename_issues)
        self.btn_quick_fix.clicked.connect(self._on_quick_fix)
        self.btn_translate.clicked.connect(self._on_translate_all)
        self.btn_updates.clicked.connect(self._on_check_updates)
        self.btn_settings.clicked.connect(self._on_settings)
        self.btn_history.clicked.connect(self._on_history)
        self.progress_bar.stop_requested.connect(self._on_stop)
        self.progress_bar.apply_requested.connect(self._on_apply)
        self.progress_bar.revert_requested.connect(self._on_history)
        self.preview.retry_requested.connect(self._on_retry_file)
        self.preview.approved_count_changed.connect(self.progress_bar.set_approved_count)

    def _check_updates_on_startup(self):
        self._update_controller.check_for_updates(manual=False)

    def _on_check_updates(self):
        self._update_controller.check_for_updates(manual=True)

    def dragEnterEvent(self, event):
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event):
        paths = [url.toLocalFile() for url in event.mimeData().urls() if url.toLocalFile()]
        if paths:
            self._start_scan(paths)

    def _on_clear(self):
        for w in list(self._scan_workers):
            w.cancel()
        if self._translation_worker:
            self._translation_worker.cancel()
        for w in list(self._retry_workers):
            w.cancel()
        self._retrying_paths.clear()
        self._preview_mode = ""
        self.file_queue.clear()
        self.preview.clear()
        self.progress_bar.reset()
        self.statusBar().clearMessage()

    def _on_scan_filename_issues(self):
        files = self.file_queue.get_all_files()
        if not files:
            QMessageBox.information(self, "Filename Issues", "Add files or folders before scanning.")
            return
        issues = audit_paths(files, self.config)
        self.preview.clear()
        self._preview_mode = "issues"
        if not issues:
            self.progress_bar.reset()
            self.statusBar().showMessage("No filename issues found")
            QMessageBox.information(self, "Filename Issues", "No filename issues found.")
            return
        self.preview.begin_bulk()
        try:
            for issue in issues:
                self.preview.add_row(issue.path, issue.original_name)
                self.preview.set_translated(issue.path, issue.fixed_name)
                row = self.preview._row_for(issue.path)
                if row is not None:
                    note = "\n".join(issue.issues)
                    for col in (self.preview.ORIG_COL, self.preview.TRANS_COL):
                        item = self.preview.table.item(row, col)
                        if item:
                            item.setToolTip(note)
                self.file_queue.set_status(issue.path, "issue")
        finally:
            self.preview.end_bulk()
        self.progress_bar.set_total(len(issues))
        self.progress_bar.set_progress(len(issues), len(issues))
        self.progress_bar.set_approved_count(self.preview.approved_count)
        self._refresh_summary()
        self.statusBar().showMessage(f"{len(issues)} filename issue(s) found")

    def _on_quick_fix(self):
        if self._preview_mode != "issues" or not self.preview.get_approved_renames():
            self._on_scan_filename_issues()
            approved = self.preview.get_approved_renames()
            if not approved:
                return
            reply = QMessageBox.question(
                self,
                "Confirm Quick Fix",
                f"Apply safe filename fixes to {len(approved)} file(s)?",
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            )
            if reply != QMessageBox.StandardButton.Yes:
                return
        self._on_apply()

    def _on_add_folder(self):
        folder = QFileDialog.getExistingDirectory(self, "Select Folder")
        if folder:
            self._start_scan([folder])

    def _on_add_files(self):
        exts = " ".join(f"*{e}" for e in self.config.file_extensions)
        files, _ = QFileDialog.getOpenFileNames(
            self, "Select Files", filter=f"Supported Files ({exts});;All Files (*)"
        )
        if files:
            self._start_scan(files)

    def _start_scan(self, paths: list):
        worker = ScanWorker(
            paths, set(self.config.file_extensions), self.config.scan_subdirectories
        )
        worker.file_found.connect(self.file_queue.add_file)
        self._scan_workers.append(worker)

        def _on_finished(n, w=worker):
            self.statusBar().showMessage(f"{n} file{'s' if n != 1 else ''} scanned")
            if w in self._scan_workers:
                self._scan_workers.remove(w)

        worker.finished.connect(_on_finished)
        worker.start()

    def _get_provider(self):
        if self.config.provider == "deepl" and self.config.deepl_key:
            return DeepLProvider(self.config.deepl_key, self.config.request_timeout_s)
        if self.config.provider == "openrouter" and self.config.openrouter_key:
            return OpenRouterProvider(
                self.config.openrouter_key,
                self.config.openrouter_model,
                self.config.request_timeout_s,
            )
        return None

    def _on_translate_all(self):
        if self._translation_worker is not None:
            return
        files = self.file_queue.get_pending_files()
        if not files:
            return
        provider = self._get_provider()
        if not provider:
            QMessageBox.warning(
                self, "No API Configured",
                "Configure an API key in Settings before translating."
            )
            return
        if self._preview_mode == "issues":
            self.preview.clear()
        self._preview_mode = "translate"
        jobs = []
        self.statusBar().showMessage(f"Preparing {len(files)} files…")
        self.preview.table.setUpdatesEnabled(False)
        self.preview.table.setSortingEnabled(False)
        try:
            for fp in files:
                stem = Path(fp).stem
                segs = parse_filename(stem)
                jp = collect_japanese(segs)
                if not jp:
                    self.file_queue.set_status(fp, "no-op")
                    continue
                self.preview.store_segments(fp, segs)
                self.preview.add_row(fp, Path(fp).name)
                jobs.append(TranslationJob(
                    file_id=fp,
                    japanese_segments=[t for _, t in jp],
                    segment_indices=[i for i, _ in jp],
                ))
        finally:
            self.preview.table.setUpdatesEnabled(True)
        if not jobs:
            self.statusBar().showMessage("No Japanese filenames found to translate")
            return
        is_deepl = self.config.provider == "deepl"
        batch_size = 50 if is_deepl else 5
        max_texts = 50 if is_deepl else 20
        w = TranslationWorker(
            provider,
            jobs,
            batch_size=batch_size,
            delay_ms=self.config.batch_delay_ms,
            max_texts_per_batch=max_texts,
        )
        w.file_status_changed.connect(self.file_queue.set_status)
        w.translation_result.connect(self._on_translation_result)
        w.translation_error.connect(self.preview.set_error)
        w.progress_updated.connect(self.progress_bar.set_progress)
        w.eta_updated.connect(self.progress_bar.set_eta)
        w.finished.connect(self.preview.end_bulk)
        w.finished.connect(self._on_translation_done)
        self._result_count = 0
        self.preview.begin_bulk()
        self._translation_worker = w
        self.progress_bar.set_total(len(jobs))
        self.progress_bar.set_running(True)
        self.btn_translate.setEnabled(False)
        w.start()

    def _on_translation_result(self, file_id: str, indices: list, translated: list):
        if self.preview._row_for(file_id) is None:
            return
        segs = self.preview.get_segments(file_id)
        reconstructed = reconstruct(segs, dict(zip(indices, translated)))
        ext = Path(file_id).suffix
        sanitized = sanitize(reconstructed, self.config.sanitization)
        limit = self.config.max_filename_chars
        stem = safe_filename_length(sanitized, ext, max_chars=limit)
        if not stem:
            self.preview.set_error(file_id, "Filename is empty after sanitization")
            self.file_queue.set_status(file_id, "error")
            return
        self.preview.set_translated(file_id, stem + ext)
        self._result_count += 1
        if self._result_count % 50 == 0:
            self.progress_bar.set_approved_count(self.preview.approved_count)

    def _refresh_summary(self):
        approved = self.preview.count_by_status("approved")
        errors = self.preview.count_by_status("error")
        conflicts = self.preview.count_by_status("conflict")
        self.progress_bar.set_summary(approved, errors, conflicts)

    def _on_translation_done(self):
        self._translation_worker = None
        self.btn_translate.setEnabled(True)
        self.progress_bar.set_running(False)
        self.progress_bar.set_approved_count(self.preview.approved_count)
        self._refresh_summary()
        errors = self.preview.count_by_status("error")
        conflicts = self.preview.count_by_status("conflict")
        if errors + conflicts > 0:
            self.preview.btn_show_issues.click()

    def _on_retry_file(self, fp: str):
        if fp in self._retrying_paths:
            return
        provider = self._get_provider()
        if not provider:
            QMessageBox.warning(
                self, "No API Configured",
                "Configure an API key in Settings before retrying."
            )
            return
        segs = self.preview.get_segments(fp)
        if not segs:
            segs = parse_filename(Path(fp).stem)
            self.preview.store_segments(fp, segs)
        jp = collect_japanese(segs)
        if not jp:
            return
        self._retrying_paths.add(fp)
        self.preview.set_pending(fp)
        self.file_queue.set_status(fp, "translating")
        job = TranslationJob(
            file_id=fp,
            japanese_segments=[t for _, t in jp],
            segment_indices=[i for i, _ in jp],
        )
        w = TranslationWorker(provider, [job], batch_size=1, delay_ms=0, max_texts_per_batch=50)
        w.file_status_changed.connect(self.file_queue.set_status)
        w.translation_result.connect(self._on_translation_result)
        w.translation_error.connect(self.preview.set_error)

        def _on_retry_done(ww=w, path=fp):
            self._retrying_paths.discard(path)
            if ww in self._retry_workers:
                self._retry_workers.remove(ww)
            self.progress_bar.set_approved_count(self.preview.approved_count)
            self._refresh_summary()

        w.finished.connect(_on_retry_done)
        self._retry_workers.append(w)
        w.start()

    def _on_stop(self):
        if self._translation_worker:
            self._translation_worker.cancel()

    def _on_apply(self):
        approved = self.preview.get_approved_renames()
        if not approved:
            return
        invalid = []
        for _, new in approved:
            ok, reason = validate_manual_filename(new)
            if not ok:
                invalid.append(f"{new!r}: {reason}")
        if invalid:
            QMessageBox.warning(
                self,
                "Invalid Filenames",
                f"{len(invalid)} target filename(s) are invalid:\n" + "\n".join(invalid[:5]),
            )
            return
        renames = [
            (old, os.path.join(os.path.dirname(old), new))
            for old, new in approved
        ]
        conflicts = check_conflicts(renames)
        if conflicts:
            QMessageBox.warning(
                self, "Filename Conflicts",
                f"{len(conflicts)} output names conflict. Resolve them before applying."
            )
            return
        fs_conflicts = check_filesystem_conflicts(renames)
        if fs_conflicts:
            QMessageBox.warning(
                self, "Files Already Exist",
                f"{len(fs_conflicts)} target filenames already exist on disk. "
                "Edit the translations to use unique names before applying."
            )
            return
        missing = check_missing_sources(renames)
        if missing:
            reply = QMessageBox.question(
                self, "Missing Source Files",
                f"{len(missing)} source files not found. Skip and continue?",
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            )
            if reply != QMessageBox.StandardButton.Yes:
                return
            missing_set = set(missing)
            renames = [(o, n) for o, n in renames if o not in missing_set]
        if not renames:
            return
        results = apply_renames(renames)
        session = {
            "timestamp": datetime.now().isoformat(timespec="seconds"),
            "provider": self.config.provider if self._preview_mode != "issues" else "quick-fix",
            "model": (
                self.config.openrouter_model
                if self._preview_mode != "issues" and self.config.provider == "openrouter"
                else None
            ),
            "source_dirs": list({os.path.dirname(r["old_path"]) for r in results}),
            "files": results,
            "stats": {
                "renamed": sum(1 for r in results if r["status"] == "renamed"),
                "failed": sum(1 for r in results if r["status"] == "failed"),
            },
        }
        if session["stats"]["renamed"] > 0:
            save_session(session)
        for r in results:
            if r["status"] == "renamed":
                self.preview.mark_applied(r["old_path"])
                self.file_queue.update_path(r["old_path"], r["new_path"])
            else:
                self.preview.mark_failed(r["old_path"], r.get("error") or "")
        self._refresh_summary()
        n, f = session["stats"]["renamed"], session["stats"]["failed"]
        self.statusBar().showMessage(f"Applied: {n} renamed, {f} failed")

        def _s(count):
            return "s" if count != 1 else ""

        if f:
            QMessageBox.warning(
                self, "Apply Complete",
                f"{n} file{_s(n)} renamed successfully.\n{f} file{_s(f)} could not be renamed."
            )
        else:
            QMessageBox.information(
                self, "Apply Complete",
                f"✓ {n} file{_s(n)} renamed successfully."
            )

    def closeEvent(self, event):
        workers = list(self._scan_workers) + list(self._retry_workers)
        if self._translation_worker:
            workers.append(self._translation_worker)
        for w in workers:
            w.cancel()
        for w in workers:
            if w.isRunning():
                w.wait(2000)
        self._update_controller.shutdown(timeout_ms=2000)
        event.accept()

    def _on_settings(self):
        dlg = SettingsDialog(self.config, parent=self)
        if dlg.exec():
            self.config.save()

    def _on_history(self):
        dlg = HistoryDialog(parent=self)
        if dlg.exec() and dlg.reverted_pairs:
            for new_path, old_path in dlg.reverted_pairs:
                self.file_queue.update_path(new_path, old_path)
            self.statusBar().showMessage(
                f"Reverted {len(dlg.reverted_pairs)} file(s)"
            )
