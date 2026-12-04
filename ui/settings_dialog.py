from PyQt6.QtWidgets import (
    QDialog, QVBoxLayout, QHBoxLayout, QTabWidget, QWidget, QGroupBox,
    QRadioButton, QLineEdit, QPushButton, QLabel, QComboBox, QCheckBox,
    QGridLayout, QListWidget, QMessageBox, QHeaderView, QTableWidget,
    QTableWidgetItem, QSpinBox
)
from PyQt6.QtCore import QLocale, QThread, pyqtSignal
from config import AppConfig
from api.deepl_provider import DeepLProvider
from api.openrouter_provider import OpenRouterProvider
from core.sanitizer import sanitize as _sanitize


class _ApiTaskWorker(QThread):
    succeeded = pyqtSignal(object)
    failed = pyqtSignal(str)

    def __init__(self, fn, parent=None):
        super().__init__(parent)
        self._fn = fn

    def run(self):
        try:
            self.succeeded.emit(self._fn())
        except Exception as exc:
            self.failed.emit(str(exc))


class SettingsDialog(QDialog):
    def __init__(self, config: AppConfig, preview_samples: list[str] | None = None, parent=None):
        super().__init__(parent)
        self.config = config
        self._samples = preview_samples or ["SSIS-123 🔥田中美久.mp4", "title：special／file.mp4"]
        self._api_workers: list[_ApiTaskWorker] = []
        self.setWindowTitle("Settings")
        self.setMinimumSize(680, 600)
        self.resize(700, 660)
        self._build_ui()
        self._load()

    def _build_ui(self):
        v = QVBoxLayout(self)
        v.setContentsMargins(0, 0, 0, 0)
        self.tabs = QTabWidget()
        self.tabs.addTab(self._api_tab(), "API")
        self.tabs.addTab(self._san_tab(), "Sanitization")
        self.tabs.addTab(self._filt_tab(), "File Filters")
        self.tabs.addTab(self._app_tab(), "App")
        v.addWidget(self.tabs)
        footer = QWidget()
        footer.setObjectName("dialog-footer")
        fl = QHBoxLayout(footer)
        fl.setContentsMargins(16, 10, 16, 10)
        fl.addStretch()
        b_cancel = QPushButton("Cancel")
        b_cancel.clicked.connect(self.reject)
        b_save = QPushButton("Save Settings")
        b_save.setObjectName("btn-primary")
        b_save.clicked.connect(self._save)
        fl.addWidget(b_cancel)
        fl.addWidget(b_save)
        v.addWidget(footer)

    def _api_tab(self) -> QWidget:
        w = QWidget()
        v = QVBoxLayout(w)
        v.setContentsMargins(16, 16, 16, 16)
        v.setSpacing(12)
        pg = QGroupBox("Translation Provider")
        ph = QHBoxLayout(pg)
        self._r_deepl = QRadioButton("DeepL")
        self._r_or = QRadioButton("OpenRouter")
        ph.addWidget(self._r_deepl)
        ph.addWidget(self._r_or)
        ph.addStretch()
        self._r_deepl.toggled.connect(self._toggle_provider)
        v.addWidget(pg)

        self._dg = QGroupBox("DeepL API")
        dv = QVBoxLayout(self._dg)
        dr = QHBoxLayout()
        self._dk = QLineEdit()
        self._dk.setPlaceholderText("API Key (ends :fx for free tier)")
        self._dk.setEchoMode(QLineEdit.EchoMode.Password)
        self._bt_dl = QPushButton("Test Connection")
        self._bt_dl.clicked.connect(self._test_deepl)
        dr.addWidget(self._dk)
        dr.addWidget(self._bt_dl)
        dv.addLayout(dr)
        self._ds = QLabel("")
        dv.addWidget(self._ds)
        v.addWidget(self._dg)

        self._og = QGroupBox("OpenRouter API")
        ov = QVBoxLayout(self._og)
        orow = QHBoxLayout()
        self._ok = QLineEdit()
        self._ok.setPlaceholderText("API Key (sk-or-v1-…)")
        self._ok.setEchoMode(QLineEdit.EchoMode.Password)
        self._bt_or = QPushButton("Test Connection")
        self._bt_or.clicked.connect(self._test_or)
        orow.addWidget(self._ok)
        orow.addWidget(self._bt_or)
        ov.addLayout(orow)
        mr = QHBoxLayout()
        mr.addWidget(QLabel("Model:"))
        self._mc = QComboBox()
        self._mc.setEditable(True)
        self._b_ref = QPushButton("↺")
        self._b_ref.setFixedWidth(32)
        self._b_ref.setToolTip("Fetch available OpenRouter models")
        self._b_ref.clicked.connect(self._refresh_models)
        mr.addWidget(self._mc, stretch=1)
        mr.addWidget(self._b_ref)
        ov.addLayout(mr)
        self._os = QLabel("")
        ov.addWidget(self._os)
        v.addWidget(self._og)

        net_group = QGroupBox("Request Timing")
        ng = QHBoxLayout(net_group)
        ng.addWidget(QLabel("Batch delay (ms):"))
        self._batch_delay = QSpinBox()
        self._batch_delay.setLocale(QLocale(QLocale.Language.English))
        self._batch_delay.setRange(0, 10000)
        self._batch_delay.setSingleStep(50)
        ng.addWidget(self._batch_delay)
        ng.addSpacing(16)
        ng.addWidget(QLabel("Timeout (s):"))
        self._request_timeout = QSpinBox()
        self._request_timeout.setLocale(QLocale(QLocale.Language.English))
        self._request_timeout.setRange(5, 180)
        ng.addWidget(self._request_timeout)
        ng.addStretch()
        v.addWidget(net_group)

        v.addStretch()
        return w

    def _san_tab(self) -> QWidget:
        w = QWidget()
        v = QVBoxLayout(w)
        v.setContentsMargins(16, 16, 16, 16)
        v.setSpacing(10)
        rules = [
            ("remove_illegal", "Remove Windows-illegal chars", r'\ / : * ? " < > |'),
            ("remove_emoji", "Remove emojis", "Strips emoji Unicode ranges"),
            ("strip_dots_spaces", "Strip leading/trailing dots/spaces", "Windows forbids trailing ."),
            ("normalize_fullwidth", "Normalize full-width → ASCII", "ａｂｃ → abc"),
            ("remove_control_chars", "Remove control characters", "Strips invisible chars"),
            ("collapse_spaces", "Collapse multiple spaces", '"a  b" → "a b"'),
        ]
        self._sc: dict[str, QCheckBox] = {}
        grid = QGridLayout()
        grid.setSpacing(8)
        for i, (key, label, desc) in enumerate(rules):
            cb = QCheckBox(label)
            dl = QLabel(desc)
            dl.setStyleSheet("color:#9ca3af;font-size:10px;")
            cell = QWidget()
            cl = QVBoxLayout(cell)
            cl.setContentsMargins(0, 0, 0, 0)
            cl.setSpacing(1)
            cl.addWidget(cb)
            cl.addWidget(dl)
            grid.addWidget(cell, i // 2, i % 2)
            self._sc[key] = cb
            cb.stateChanged.connect(self._refresh_preview)
        v.addLayout(grid)
        rr = QHBoxLayout()
        rr.addWidget(QLabel("Replace removed chars with:"))
        self._rn = QRadioButton("nothing")
        self._ru = QRadioButton("underscore _")
        self._rd = QRadioButton("dash -")
        for rb in (self._rn, self._ru, self._rd):
            rr.addWidget(rb)
            rb.toggled.connect(self._refresh_preview)
        rr.addStretch()
        v.addLayout(rr)
        trim_row = QHBoxLayout()
        trim_row.addWidget(QLabel("Auto-trim filename to max chars (0 = off):"))
        self._max_chars = QSpinBox()
        self._max_chars.setLocale(QLocale(QLocale.Language.English))
        self._max_chars.setRange(0, 255)
        self._max_chars.setSpecialValueText("Off (0)")
        self._max_chars.setToolTip(
            "0 = disabled. Windows allows up to 255 chars per filename component.\n"
            "Set to e.g. 200 for a safety margin on deeply nested paths.\n"
            "Trimming happens after translation, before the hard 255-byte UTF-8 limit."
        )
        trim_row.addWidget(self._max_chars)
        trim_row.addStretch()
        v.addLayout(trim_row)

        qg = QGroupBox("Quick Fix")
        qv = QVBoxLayout(qg)
        quick_rules = [
            ("fix_long_names", "Trim long filenames"),
            ("fix_trailing_dots_spaces", "Remove trailing spaces/dots"),
            ("fix_hidden_leading_dot", "Remove hidden-style leading dot"),
            ("fix_reserved_names", "Avoid reserved Windows names"),
            ("fix_illegal_chars", "Remove Windows-illegal characters"),
            ("fix_unreadable_chars", "Remove invisible/private-use characters"),
            ("fix_emoji", "Remove emojis/pictographs"),
            ("fix_fullwidth", "Normalize full-width characters"),
            ("fix_repeated_spaces", "Collapse repeated spaces"),
            ("remove_trailing_tags", "Remove trailing tags: (AI Generated), [Digital], (English), [MTL]"),
        ]
        self._qf: dict[str, QCheckBox] = {}
        qgrid = QGridLayout()
        qgrid.setSpacing(6)
        for i, (key, label) in enumerate(quick_rules):
            cb = QCheckBox(label)
            qgrid.addWidget(cb, i // 2, i % 2)
            self._qf[key] = cb
        qv.addLayout(qgrid)
        v.addWidget(qg)

        pg = QGroupBox("Live Preview")
        pl = QVBoxLayout(pg)
        self._pt = QTableWidget(len(self._samples), 2)
        self._pt.setHorizontalHeaderLabels(["Before", "After"])
        self._pt.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeMode.Stretch)
        self._pt.setFixedHeight(80)
        self._pt.verticalHeader().setVisible(False)
        self._pt.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)
        pl.addWidget(self._pt)
        v.addWidget(pg)
        v.addStretch()
        return w

    def _filt_tab(self) -> QWidget:
        w = QWidget()
        v = QVBoxLayout(w)
        v.setContentsMargins(16, 16, 16, 16)
        v.setSpacing(8)
        self._subdirs = QCheckBox("Include files in subfolders recursively")
        v.addWidget(self._subdirs)
        v.addWidget(QLabel("File extensions to include:"))
        self._el = QListWidget()
        self._el.setFixedHeight(160)
        v.addWidget(self._el)
        er = QHBoxLayout()
        self._ei = QLineEdit()
        self._ei.setPlaceholderText(".mp4")
        ba = QPushButton("Add")
        ba.clicked.connect(self._add_ext)
        br = QPushButton("Remove")
        br.clicked.connect(self._rm_ext)
        er.addWidget(self._ei)
        er.addWidget(ba)
        er.addWidget(br)
        v.addLayout(er)
        v.addStretch()
        return w

    def _app_tab(self) -> QWidget:
        w = QWidget()
        v = QVBoxLayout(w)
        v.setContentsMargins(16, 16, 16, 16)
        v.setSpacing(8)
        self._update_startup = QCheckBox("Check for updates when the app starts")
        v.addWidget(self._update_startup)
        note = QLabel("Manual update checks are always available from the main toolbar.")
        note.setStyleSheet("color:#6b7280;")
        v.addWidget(note)
        v.addStretch()
        return w

    def _load(self):
        (self._r_deepl if self.config.provider == "deepl" else self._r_or).setChecked(True)
        self._dk.setText(self.config.deepl_key)
        self._ok.setText(self.config.openrouter_key)
        self._mc.addItem(self.config.openrouter_model)
        self._mc.setCurrentText(self.config.openrouter_model)
        self._batch_delay.setValue(self.config.batch_delay_ms)
        self._request_timeout.setValue(self.config.request_timeout_s)
        san = self.config.sanitization
        for key, cb in self._sc.items():
            cb.setChecked(getattr(san, key, False))
        rep = san.replacement_char
        (self._ru if rep == "_" else self._rd if rep == "-" else self._rn).setChecked(True)
        self._max_chars.setValue(self.config.max_filename_chars)
        for key, cb in self._qf.items():
            cb.setChecked(getattr(self.config.quick_fix, key, False))
        self._subdirs.setChecked(self.config.scan_subdirectories)
        self._update_startup.setChecked(self.config.check_updates_on_startup)
        for ext in self.config.file_extensions:
            self._el.addItem(ext)
        self._toggle_provider()
        self._refresh_preview()

    def _save(self):
        self.config.provider = "deepl" if self._r_deepl.isChecked() else "openrouter"
        self.config.deepl_key = self._dk.text().strip()
        self.config.openrouter_key = self._ok.text().strip()
        self.config.openrouter_model = self._mc.currentText().strip()
        self.config.batch_delay_ms = self._batch_delay.value()
        self.config.request_timeout_s = self._request_timeout.value()
        san = self.config.sanitization
        for key, cb in self._sc.items():
            setattr(san, key, cb.isChecked())
        san.replacement_char = "_" if self._ru.isChecked() else "-" if self._rd.isChecked() else ""
        for key, cb in self._qf.items():
            setattr(self.config.quick_fix, key, cb.isChecked())
        self.config.max_filename_chars = self._max_chars.value()
        self.config.scan_subdirectories = self._subdirs.isChecked()
        self.config.check_updates_on_startup = self._update_startup.isChecked()
        self.config.file_extensions = [self._el.item(i).text() for i in range(self._el.count())]
        self.accept()

    def _toggle_provider(self):
        is_dl = self._r_deepl.isChecked()
        self._dg.setEnabled(is_dl)
        self._og.setEnabled(not is_dl)

    def _run_api_task(self, fn, on_ok, on_err, on_done):
        worker = _ApiTaskWorker(fn, parent=self)
        self._api_workers.append(worker)
        worker.succeeded.connect(on_ok)
        worker.failed.connect(on_err)

        def _cleanup(w=worker):
            if w in self._api_workers:
                self._api_workers.remove(w)
            on_done()

        worker.finished.connect(_cleanup)
        worker.start()

    def _test_deepl(self):
        key = self._dk.text().strip()
        if not key:
            self._ds.setStyleSheet("color:#b45309;")
            self._ds.setText("⚠ Enter API key first")
            return
        self._bt_dl.setEnabled(False)
        self._ds.setStyleSheet("color:#6b7280;")
        self._ds.setText("Testing…")
        timeout = self._request_timeout.value()

        def _work():
            provider = DeepLProvider(key, timeout=timeout)
            try:
                return provider.test_connection()
            finally:
                provider.close()

        def _done(r):
            msg = f"{'✓' if r['ok'] else '✕'} {r['message']}"
            if r.get("quota"):
                msg += f"  ·  {r['quota']}"
            self._ds.setStyleSheet(f"color:{'#10b981' if r['ok'] else '#ef4444'};")
            self._ds.setText(msg)

        def _err(msg):
            self._ds.setStyleSheet("color:#ef4444;")
            self._ds.setText(f"✕ {msg}")

        self._run_api_task(_work, _done, _err, lambda: self._bt_dl.setEnabled(True))

    def _test_or(self):
        key = self._ok.text().strip()
        if not key:
            self._os.setStyleSheet("color:#b45309;")
            self._os.setText("⚠ Enter API key first")
            return
        self._bt_or.setEnabled(False)
        self._os.setStyleSheet("color:#6b7280;")
        self._os.setText("Testing…")
        model = self._mc.currentText().strip()
        timeout = self._request_timeout.value()

        def _work():
            provider = OpenRouterProvider(key, model, timeout=timeout)
            try:
                return provider.test_connection()
            finally:
                provider.close()

        def _done(r):
            msg = f"{'✓' if r['ok'] else '✕'} {r['message']}"
            if r.get("quota"):
                msg += f"  ·  {r['quota']}"
            self._os.setStyleSheet(f"color:{'#10b981' if r['ok'] else '#ef4444'};")
            self._os.setText(msg)

        def _err(msg):
            self._os.setStyleSheet("color:#ef4444;")
            self._os.setText(f"✕ {msg}")

        self._run_api_task(_work, _done, _err, lambda: self._bt_or.setEnabled(True))

    def _refresh_models(self):
        key = self._ok.text().strip()
        if not key:
            self._os.setStyleSheet("color:#b45309;")
            self._os.setText("⚠ Enter API key first")
            return
        self._b_ref.setEnabled(False)
        self._os.setStyleSheet("color:#6b7280;")
        self._os.setText("Loading models…")
        timeout = self._request_timeout.value()

        def _work():
            provider = OpenRouterProvider(key, "", timeout=timeout)
            try:
                return provider.list_models()
            finally:
                provider.close()

        def _done(models):
            cur = self._mc.currentText()
            self._mc.clear()
            self._mc.addItems(models)
            if cur in models:
                self._mc.setCurrentText(cur)
            elif cur:
                self._mc.setCurrentText(cur)
            self._os.setStyleSheet("color:#10b981;")
            self._os.setText(f"✓ Loaded {len(models)} models")

        def _err(msg):
            self._os.setStyleSheet("color:#ef4444;")
            self._os.setText(f"✕ {msg}")
            QMessageBox.warning(self, "Error", msg)

        self._run_api_task(_work, _done, _err, lambda: self._b_ref.setEnabled(True))

    def closeEvent(self, event):
        for w in list(self._api_workers):
            if w.isRunning():
                w.wait(2000)
        event.accept()

    def _add_ext(self):
        ext = self._ei.text().strip()
        if ext and not ext.startswith("."):
            ext = "." + ext
        if ext:
            existing = [self._el.item(i).text().lower() for i in range(self._el.count())]
            if ext.lower() not in existing:
                self._el.addItem(ext.lower())
            self._ei.clear()

    def _rm_ext(self):
        for item in self._el.selectedItems():
            self._el.takeItem(self._el.row(item))

    def _refresh_preview(self):
        from config import SanitizationConfig
        san = SanitizationConfig()
        for key, cb in self._sc.items():
            setattr(san, key, cb.isChecked())
        san.replacement_char = "_" if self._ru.isChecked() else "-" if self._rd.isChecked() else ""
        for i, sample in enumerate(self._samples):
            after = _sanitize(sample, san)
            self._pt.setItem(i, 0, QTableWidgetItem(sample))
            self._pt.setItem(i, 1, QTableWidgetItem(after))
