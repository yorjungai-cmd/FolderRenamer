import os
import re
import unicodedata
from collections import defaultdict
from PyQt6.QtWidgets import (
    QWidget, QVBoxLayout, QHBoxLayout, QTableWidget, QTableWidgetItem,
    QHeaderView, QComboBox, QPushButton, QLabel, QLineEdit
)
from PyQt6.QtCore import Qt, QSize, pyqtSignal
from PyQt6.QtGui import QColor
from config import AppConfig
from core.rename_engine import safe_filename_length
from core.sanitizer import is_reserved_windows_name


WARN_CHARS = 200
MAX_CHARS = 255
_ILLEGAL_MANUAL_RE = re.compile(r'[\\/:*?"<>|]')


def filename_length_state(filename: str) -> str:
    n = len(filename)
    if n > MAX_CHARS:
        return "exceeds_limit"
    if n > WARN_CHARS:
        return "near_limit"
    return "normal"


def validate_manual_filename(filename: str) -> tuple[bool, str]:
    """Validate a user-edited target filename to prevent invalid or unsafe renames."""
    if not filename or not filename.strip():
        return False, "Filename cannot be empty"
    if filename in (".", ".."):
        return False, "Invalid filename"
    if "/" in filename or "\\" in filename:
        return False, "Filename cannot contain path separators"
    if _ILLEGAL_MANUAL_RE.search(filename):
        return False, 'Filename contains illegal Windows characters (\\ / : * ? " < > |)'
    if any(unicodedata.category(ch) in {"Cc", "Cf", "Cs", "Co"} for ch in filename):
        return False, "Filename contains invisible or control characters"
    if filename != filename.rstrip(" ."):
        return False, "Filename cannot end with a space or dot on Windows"
    stem, _ = os.path.splitext(filename)
    if not stem or not stem.strip(" ."):
        return False, "Filename stem cannot be empty"
    if is_reserved_windows_name(stem):
        return False, f"'{stem}' is a reserved Windows device name"
    if len(filename.encode("utf-8")) > 255:
        return False, "Filename exceeds 255 UTF-8 bytes"
    return True, ""


def trim_filename_for_preview(filename: str, max_filename_chars: int) -> str:
    stem, ext = os.path.splitext(filename)
    if max_filename_chars > 0:
        limit = max_filename_chars
    else:
        limit = max(WARN_CHARS - len(ext), 0)
    return safe_filename_length(stem, ext, max_chars=limit) + ext


def _norm_folder(path: str) -> str:
    return os.path.normcase(os.path.abspath(os.path.dirname(path)))


class PreviewPanel(QWidget):
    S_COL, ORIG_COL, TRANS_COL, ACT_COL = 0, 1, 2, 3
    retry_requested = pyqtSignal(str)
    approved_count_changed = pyqtSignal(int)

    def __init__(self, config: AppConfig, parent=None):
        super().__init__(parent)
        self.config = config
        self._segments: dict = {}
        self._row_map: dict = {}
        self._bulk: bool = False
        self._bulk_dirty_folders: set = set()
        self._cnt_approved: int = 0
        self._cnt_error: int = 0
        self._cnt_conflict: int = 0
        self._search_text: str = ""
        self._build_ui()

    def _build_ui(self):
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(0)
        hdr = QWidget()
        hdr.setObjectName("panel-header")
        hl = QHBoxLayout(hdr)
        hl.setContentsMargins(12, 6, 12, 6)
        title = QLabel("TRANSLATION PREVIEW")
        title.setObjectName("header")
        hl.addWidget(title)
        hl.addStretch()
        self._search = QLineEdit()
        self._search.setPlaceholderText("Search files…")
        self._search.setClearButtonEnabled(True)
        self._search.setFixedWidth(180)
        self._search.textChanged.connect(self._on_search_changed)
        hl.addWidget(self._search)
        hl.addWidget(QLabel("Filter:"))
        self._filter = QComboBox()
        self._filter.addItems([
            "All", "Issues", "Approved", "Errors", "Conflicts", "Pending",
            "Char Near Limit", "Char Exceeds Limit"
        ])
        self._filter.currentTextChanged.connect(self._on_filter_changed)
        hl.addWidget(self._filter)
        self.btn_show_issues = QPushButton("⚠ Issues")
        self.btn_show_issues.setObjectName("btn-warning")
        self.btn_show_issues.setToolTip("Show only errors and conflicts that need attention")
        self.btn_show_issues.clicked.connect(lambda: self._filter.setCurrentText("Issues"))
        btn_aa = QPushButton("✓ All")
        btn_aa.setObjectName("btn-success")
        btn_aa.setToolTip("Approve all ready rows (skips errors, conflicts, and pending)")
        btn_ra = QPushButton("✕ All")
        btn_ra.setObjectName("btn-danger")
        btn_ra.setToolTip("Reject all pending-approval rows")
        self.btn_trim_all = QPushButton("✂ Trim All")
        self.btn_trim_all.setObjectName("btn-warning")
        self.btn_trim_all.setToolTip("Trim all translated filenames that are near or over the length limit")
        btn_aa.clicked.connect(self._approve_all)
        btn_ra.clicked.connect(self._reject_all)
        self.btn_trim_all.clicked.connect(self._trim_all)
        hl.addWidget(self.btn_show_issues)
        hl.addWidget(btn_aa)
        hl.addWidget(self.btn_trim_all)
        hl.addWidget(btn_ra)
        layout.addWidget(hdr)
        self.table = QTableWidget()
        self.table.setColumnCount(4)
        self.table.setHorizontalHeaderLabels(["", "Original", "Translated", "Actions"])
        h = self.table.horizontalHeader()
        h.setSectionResizeMode(self.S_COL, QHeaderView.ResizeMode.Fixed)
        h.setSectionResizeMode(self.ORIG_COL, QHeaderView.ResizeMode.Stretch)
        h.setSectionResizeMode(self.TRANS_COL, QHeaderView.ResizeMode.Stretch)
        h.setSectionResizeMode(self.ACT_COL, QHeaderView.ResizeMode.Fixed)
        self.table.setColumnWidth(self.S_COL, 28)
        self.table.setColumnWidth(self.ACT_COL, 136)
        self.table.verticalHeader().setVisible(False)
        self.table.setShowGrid(False)
        self.table.setSortingEnabled(False)
        self.table.setSelectionBehavior(QTableWidget.SelectionBehavior.SelectRows)
        self.table.setEditTriggers(QTableWidget.EditTrigger.DoubleClicked)
        layout.addWidget(self.table)
        self.table.itemChanged.connect(self._on_item_changed)

    def _row_for(self, fp: str) -> int | None:
        """Resolve a file path to its current table row, repairing _row_map if rows shifted."""
        row = self._row_map.get(fp)
        if row is not None and 0 <= row < self.table.rowCount():
            oi = self.table.item(row, self.ORIG_COL)
            if oi and oi.data(Qt.ItemDataRole.UserRole) == fp:
                return row
        self._rebuild_row_map()
        return self._row_map.get(fp)

    def _rebuild_row_map(self) -> None:
        self._row_map.clear()
        for row in range(self.table.rowCount()):
            oi = self.table.item(row, self.ORIG_COL)
            if oi:
                key = oi.data(Qt.ItemDataRole.UserRole)
                if key:
                    self._row_map[key] = row

    def store_segments(self, fp: str, segments: list):
        self._segments[fp] = segments

    def get_segments(self, fp: str) -> list:
        return self._segments.get(fp, [])

    def add_row(self, fp: str, original_name: str):
        if self._row_for(fp) is not None:
            return
        row = self.table.rowCount()
        self.table.insertRow(row)
        self._row_map[fp] = row
        self.table.blockSignals(True)
        try:
            si = QTableWidgetItem("⟳")
            si.setTextAlignment(Qt.AlignmentFlag.AlignCenter)
            si.setFlags(Qt.ItemFlag.ItemIsEnabled)
            si.setData(Qt.ItemDataRole.UserRole, "pending")
            si.setForeground(QColor("#6366f1"))
            self.table.setItem(row, self.S_COL, si)
            oi = QTableWidgetItem(original_name)
            oi.setFlags(Qt.ItemFlag.ItemIsEnabled | Qt.ItemFlag.ItemIsSelectable)
            oi.setForeground(QColor("#9ca3af"))
            oi.setData(Qt.ItemDataRole.UserRole, fp)
            self.table.setItem(row, self.ORIG_COL, oi)
            ti = QTableWidgetItem("Translating…")
            ti.setForeground(QColor("#6366f1"))
            self.table.setItem(row, self.TRANS_COL, ti)
        finally:
            self.table.blockSignals(False)

    _WARN_CHARS = WARN_CHARS
    _MAX_CHARS = MAX_CHARS

    def set_translated(self, fp: str, translated_name: str):
        row = self._row_for(fp)
        if row is None:
            return
        self.table.blockSignals(True)
        try:
            ti = self.table.item(row, self.TRANS_COL)
            if ti:
                ti.setText(translated_name)
                ti.setFlags(Qt.ItemFlag.ItemIsEnabled | Qt.ItemFlag.ItemIsSelectable | Qt.ItemFlag.ItemIsEditable)
                ti.setBackground(QColor("transparent"))
                self._apply_length_style(ti)
            si = self.table.item(row, self.S_COL)
            if si:
                old = si.data(Qt.ItemDataRole.UserRole)
                si.setText("✓")
                si.setForeground(QColor("#10b981"))
                si.setData(Qt.ItemDataRole.UserRole, "approved")
                si.setToolTip("Approved for rename")
                self._record_status_change(old, "approved")
            folder = _norm_folder(fp)
            if self._bulk:
                self._bulk_dirty_folders.add(folder)
            else:
                self._recheck_all_conflicts_in_folder(folder)
        finally:
            self.table.blockSignals(False)
        self._refresh_row_after_name_change(row, fp)

    def set_error(self, fp: str, error_msg: str):
        row = self._row_for(fp)
        if row is None:
            return
        self.table.blockSignals(True)
        try:
            ti = self.table.item(row, self.TRANS_COL)
            if ti:
                ti.setText(f"Error: {error_msg}")
                ti.setForeground(QColor("#ef4444"))
                ti.setToolTip(error_msg)
            si = self.table.item(row, self.S_COL)
            if si:
                old = si.data(Qt.ItemDataRole.UserRole)
                si.setText("✕")
                si.setForeground(QColor("#ef4444"))
                si.setData(Qt.ItemDataRole.UserRole, "error")
                si.setToolTip(error_msg)
                self._record_status_change(old, "error")
        finally:
            self.table.blockSignals(False)
        self._set_actions(row, fp, "error")

    def get_approved_renames(self) -> list[tuple[str, str]]:
        result = []
        for row in range(self.table.rowCount()):
            si = self.table.item(row, self.S_COL)
            oi = self.table.item(row, self.ORIG_COL)
            ti = self.table.item(row, self.TRANS_COL)
            if (
                si and si.data(Qt.ItemDataRole.UserRole) == "approved"
                and oi and ti and not ti.text().startswith("Error:")
            ):
                result.append((oi.data(Qt.ItemDataRole.UserRole), ti.text()))
        return result

    def count_by_status(self, status: str) -> int:
        if status == "approved":
            return self._cnt_approved
        if status == "error":
            return self._cnt_error
        if status == "conflict":
            return self._cnt_conflict
        return sum(
            1 for row in range(self.table.rowCount())
            if self.table.item(row, self.S_COL) is not None
            and self.table.item(row, self.S_COL).data(Qt.ItemDataRole.UserRole) == status
        )

    @property
    def approved_count(self) -> int:
        return self._cnt_approved

    def _record_status_change(self, old: str, new: str) -> None:
        for state, attr in (
            ("approved", "_cnt_approved"),
            ("error", "_cnt_error"),
            ("conflict", "_cnt_conflict"),
        ):
            if old == state:
                setattr(self, attr, max(0, getattr(self, attr) - 1))
            if new == state:
                setattr(self, attr, getattr(self, attr) + 1)
        if not self._bulk:
            self.approved_count_changed.emit(self._cnt_approved)

    def begin_bulk(self) -> None:
        self._bulk = True
        self._bulk_dirty_folders.clear()

    def end_bulk(self) -> None:
        self._bulk = False
        self.table.setUpdatesEnabled(False)
        self.table.blockSignals(True)
        try:
            for folder in self._bulk_dirty_folders:
                self._recheck_all_conflicts_in_folder(folder)
        finally:
            self.table.blockSignals(False)
        self._bulk_dirty_folders.clear()
        self._rebuild_row_map()
        for fp, row in self._row_map.items():
            si = self.table.item(row, self.S_COL)
            if not si:
                continue
            state = si.data(Qt.ItemDataRole.UserRole)
            if state in ("pending", "error"):
                continue
            ti = self.table.item(row, self.TRANS_COL)
            show_trim = bool(ti and self._needs_trim(ti.text()))
            self._set_actions(row, fp, "done", show_trim=show_trim)
        self._apply_filter(self._filter.currentText())
        self.table.setUpdatesEnabled(True)
        self.approved_count_changed.emit(self._cnt_approved)

    def clear(self):
        self._filter.blockSignals(True)
        self._search.blockSignals(True)
        try:
            self._filter.setCurrentText("All")
            self._search.clear()
            self._search_text = ""
        finally:
            self._filter.blockSignals(False)
            self._search.blockSignals(False)
        self.table.setRowCount(0)
        self._row_map.clear()
        self._segments.clear()
        self._bulk = False
        self._bulk_dirty_folders.clear()
        self._cnt_approved = 0
        self._cnt_error = 0
        self._cnt_conflict = 0
        self.approved_count_changed.emit(0)

    def mark_applied(self, fp: str):
        row = self._row_for(fp)
        if row is None:
            return
        self.table.blockSignals(True)
        try:
            for col in (self.S_COL, self.ORIG_COL, self.TRANS_COL):
                item = self.table.item(row, col)
                if item:
                    item.setBackground(QColor("#d1fae5"))
                    item.setForeground(QColor("#065f46"))
            ti = self.table.item(row, self.TRANS_COL)
            if ti:
                ti.setFlags(Qt.ItemFlag.ItemIsEnabled | Qt.ItemFlag.ItemIsSelectable)
            si = self.table.item(row, self.S_COL)
            if si:
                old = si.data(Qt.ItemDataRole.UserRole)
                si.setText("✓")
                si.setData(Qt.ItemDataRole.UserRole, "applied")
                si.setToolTip("Renamed on disk")
                self._record_status_change(old, "applied")
        finally:
            self.table.blockSignals(False)
        self.table.setCellWidget(row, self.ACT_COL, QWidget())

    def mark_failed(self, fp: str, error_msg: str = ""):
        row = self._row_for(fp)
        if row is None:
            return
        self.table.blockSignals(True)
        try:
            for col in (self.S_COL, self.ORIG_COL, self.TRANS_COL):
                item = self.table.item(row, col)
                if item:
                    item.setBackground(QColor("#fee2e2"))
                    item.setForeground(QColor("#991b1b"))
                    if error_msg:
                        item.setToolTip(error_msg)
            si = self.table.item(row, self.S_COL)
            if si:
                old = si.data(Qt.ItemDataRole.UserRole)
                si.setText("✕")
                si.setData(Qt.ItemDataRole.UserRole, "error")
                self._record_status_change(old, "error")
        finally:
            self.table.blockSignals(False)

    def set_pending(self, fp: str):
        row = self._row_for(fp)
        if row is None:
            return
        self.table.blockSignals(True)
        try:
            ti = self.table.item(row, self.TRANS_COL)
            if ti:
                ti.setText("Translating…")
                ti.setForeground(QColor("#6366f1"))
                ti.setFlags(Qt.ItemFlag.ItemIsEnabled)
                ti.setBackground(QColor("transparent"))
            si = self.table.item(row, self.S_COL)
            if si:
                old = si.data(Qt.ItemDataRole.UserRole)
                si.setText("⟳")
                si.setForeground(QColor("#6366f1"))
                si.setData(Qt.ItemDataRole.UserRole, "pending")
                si.setBackground(QColor("transparent"))
                self._record_status_change(old, "pending")
        finally:
            self.table.blockSignals(False)
        self._set_actions(row, fp, "pending")

    def _set_actions(self, row: int, fp: str, state: str, show_trim: bool = False):
        container = QWidget()
        hl = QHBoxLayout(container)
        hl.setContentsMargins(2, 2, 2, 2)
        hl.setSpacing(4)
        if state == "done":
            ba = self._make_action_button("✓", "preview-action-success", "Approve this rename")
            ba.clicked.connect(lambda _, f=fp: self._approve_row(f))
            brj = self._make_action_button("✕", "preview-action-danger", "Skip / reject this rename")
            brj.clicked.connect(lambda _, f=fp: self._reject_row(f))
            be = self._make_action_button("✎", "preview-action-neutral", "Edit translated filename")
            be.clicked.connect(lambda _, f=fp: self._edit_row(f))
            hl.addWidget(ba)
            hl.addWidget(brj)
            hl.addWidget(be)
            if show_trim:
                limit = self.config.max_filename_chars if self.config.max_filename_chars > 0 else self._WARN_CHARS
                bt = self._make_action_button("✂", "preview-action-warning", f"Trim filename stem to {limit} chars")
                bt.clicked.connect(lambda _, f=fp: self._trim_row(f))
                hl.addWidget(bt)
        elif state == "error":
            br = self._make_action_button("↺", "preview-action-danger", "Retry translation")
            br.clicked.connect(lambda _, f=fp: self.retry_requested.emit(f))
            be = self._make_action_button("✎", "preview-action-neutral", "Edit filename manually")
            be.clicked.connect(lambda _, f=fp: self._edit_row(f))
            hl.addWidget(br)
            hl.addWidget(be)
        hl.addStretch()
        self.table.setCellWidget(row, self.ACT_COL, container)

    def _edit_row(self, fp: str):
        row = self._row_for(fp)
        if row is None:
            return
        item = self.table.item(row, self.TRANS_COL)
        if item:
            if not (item.flags() & Qt.ItemFlag.ItemIsEditable):
                item.setFlags(
                    Qt.ItemFlag.ItemIsEnabled | Qt.ItemFlag.ItemIsSelectable | Qt.ItemFlag.ItemIsEditable
                )
            self.table.editItem(item)

    def _make_action_button(self, text: str, object_name: str, tooltip: str) -> QPushButton:
        button = QPushButton(text)
        button.setObjectName(object_name)
        button.setToolTip(tooltip)
        button.setAccessibleName(tooltip)
        button.setFixedSize(QSize(28, 24))
        button.setCursor(Qt.CursorShape.PointingHandCursor)
        return button

    def _trim_row(self, fp: str):
        row = self._row_for(fp)
        if row is None:
            return
        ti = self.table.item(row, self.TRANS_COL)
        if not ti:
            return
        current = ti.text()
        new_name = trim_filename_for_preview(current, self.config.max_filename_chars)
        if new_name == current:
            return
        self.table.blockSignals(True)
        try:
            ti.setText(new_name)
            self._apply_length_style(ti)
            self._recheck_all_conflicts_in_folder(_norm_folder(fp))
        finally:
            self.table.blockSignals(False)
        self._refresh_row_after_name_change(row, fp)

    def _trim_all(self):
        _SKIP = {"error", "rejected", "applied", "pending"}
        new_names: dict[str, str] = {}
        self._rebuild_row_map()
        for fp, row in list(self._row_map.items()):
            si = self.table.item(row, self.S_COL)
            ti = self.table.item(row, self.TRANS_COL)
            if not si or not ti:
                continue
            if si.data(Qt.ItemDataRole.UserRole) in _SKIP:
                continue
            trimmed = trim_filename_for_preview(ti.text(), self.config.max_filename_chars)
            if trimmed != ti.text():
                new_names[fp] = trimmed
        if not new_names:
            return
        self._deduplicate_trim_names(new_names)
        self.table.blockSignals(True)
        try:
            for fp, new_name in new_names.items():
                row = self._row_for(fp)
                if row is None:
                    continue
                ti = self.table.item(row, self.TRANS_COL)
                if ti:
                    ti.setText(new_name)
                    self._apply_length_style(ti)
        finally:
            self.table.blockSignals(False)
        self.table.blockSignals(True)
        try:
            for folder in {_norm_folder(fp) for fp in new_names}:
                self._recheck_all_conflicts_in_folder(folder)
        finally:
            self.table.blockSignals(False)
        for fp in new_names:
            row = self._row_for(fp)
            if row is not None:
                self._refresh_row_after_name_change(row, fp)

    def _deduplicate_trim_names(self, new_names: dict) -> None:
        trimming = set(new_names.keys())
        in_use_per_folder: dict[str, set[str]] = defaultdict(set)
        for fp, row in self._row_map.items():
            if fp in trimming:
                continue
            si = self.table.item(row, self.S_COL)
            ti = self.table.item(row, self.TRANS_COL)
            if si and ti and si.data(Qt.ItemDataRole.UserRole) not in {"error", "rejected", "pending"}:
                in_use_per_folder[_norm_folder(fp)].add(ti.text().casefold())

        by_folder: dict[str, list[str]] = defaultdict(list)
        for fp in new_names:
            by_folder[_norm_folder(fp)].append(fp)

        for folder, fps in by_folder.items():
            in_use = in_use_per_folder[folder].copy()
            for fp in fps:
                desired = new_names[fp]
                if desired.casefold() not in in_use:
                    in_use.add(desired.casefold())
                    continue
                stem, ext = os.path.splitext(desired)
                counter = 2
                tag = f"_{counter}{ext}"
                candidate = safe_filename_length(stem, tag) + tag
                while candidate.casefold() in in_use:
                    counter += 1
                    tag = f"_{counter}{ext}"
                    candidate = safe_filename_length(stem, tag) + tag
                new_names[fp] = candidate
                in_use.add(candidate.casefold())

    def _on_item_changed(self, item):
        if item.column() != self.TRANS_COL:
            return
        oi = self.table.item(item.row(), self.ORIG_COL)
        if not oi:
            return
        fp = oi.data(Qt.ItemDataRole.UserRole)
        if not fp:
            return
        new_name = item.text()
        folder = _norm_folder(fp)
        row = item.row()
        valid, reason = validate_manual_filename(new_name)
        self.table.blockSignals(True)
        try:
            si = self.table.item(row, self.S_COL)
            old_state = si.data(Qt.ItemDataRole.UserRole) if si else ""
            if not valid:
                item.setForeground(QColor("#ef4444"))
                item.setBackground(QColor("#fee2e2"))
                item.setToolTip(f"⚠ Invalid filename: {reason}")
                if si:
                    si.setText("✕")
                    si.setForeground(QColor("#ef4444"))
                    si.setData(Qt.ItemDataRole.UserRole, "error")
                    si.setToolTip(reason)
                    self._record_status_change(old_state, "error")
                self._recheck_all_conflicts_in_folder(folder)
            else:
                item.setBackground(QColor("transparent"))
                self._apply_length_style(item)
                if si and old_state in ("error", "pending"):
                    si.setText("✓")
                    si.setForeground(QColor("#10b981"))
                    si.setData(Qt.ItemDataRole.UserRole, "approved")
                    si.setToolTip("Approved for rename")
                    self._record_status_change(old_state, "approved")
                self._recheck_all_conflicts_in_folder(folder)
        finally:
            self.table.blockSignals(False)
        if valid:
            self._refresh_row_after_name_change(row, fp)
        else:
            self._set_actions(row, fp, "error")
            self._apply_filter(self._filter.currentText())

    def _apply_length_style(self, item: QTableWidgetItem):
        n = len(item.text())
        state = filename_length_state(item.text())
        item.setData(Qt.ItemDataRole.UserRole + 1, state)
        if state == "exceeds_limit":
            item.setForeground(QColor("#ef4444"))
            item.setToolTip(f"⚠ Filename is {n} chars — exceeds Windows 255-char limit; trim before applying")
        elif state == "near_limit":
            item.setForeground(QColor("#f59e0b"))
            item.setToolTip(f"⚠ Filename is {n} chars — may cause issues on deeply nested paths (limit: 255)")
        else:
            item.setForeground(QColor("#111827"))
            item.setToolTip(f"{n} chars")

    def _refresh_row_after_name_change(self, row: int, fp: str):
        if self._bulk:
            return
        ti = self.table.item(row, self.TRANS_COL)
        show_trim = bool(ti and self._needs_trim(ti.text()))
        self._set_actions(row, fp, "done", show_trim=show_trim)
        self._apply_filter(self._filter.currentText())

    def _needs_trim(self, filename: str) -> bool:
        return trim_filename_for_preview(filename, self.config.max_filename_chars) != filename

    def _recheck_all_conflicts_in_folder(self, folder: str):
        norm_target_folder = os.path.normcase(os.path.abspath(folder)) if folder else ""
        _SKIP = {"error", "pending", "applied", "rejected"}
        folder_rows = [
            (fp, r) for fp, r in self._row_map.items()
            if _norm_folder(fp) == norm_target_folder
        ]
        name_count: dict[str, int] = {}
        for fp, r in folder_rows:
            si = self.table.item(r, self.S_COL)
            ti = self.table.item(r, self.TRANS_COL)
            if si and ti and si.data(Qt.ItemDataRole.UserRole) not in _SKIP:
                key = ti.text().casefold()
                name_count[key] = name_count.get(key, 0) + 1
        for fp, r in folder_rows:
            si = self.table.item(r, self.S_COL)
            ti = self.table.item(r, self.TRANS_COL)
            if not si or not ti:
                continue
            state = si.data(Qt.ItemDataRole.UserRole)
            if state in _SKIP:
                continue
            is_conflict = name_count.get(ti.text().casefold(), 0) > 1
            if is_conflict and state != "conflict":
                ti.setBackground(QColor("#fef3c7"))
                si.setText("⚠")
                si.setForeground(QColor("#f59e0b"))
                si.setData(Qt.ItemDataRole.UserRole, "conflict")
                si.setToolTip("Duplicate target filename in the same folder")
                self._record_status_change(state, "conflict")
            elif not is_conflict and state == "conflict":
                si.setText("✓")
                si.setForeground(QColor("#10b981"))
                si.setData(Qt.ItemDataRole.UserRole, "approved")
                si.setToolTip("Approved for rename")
                ti.setBackground(QColor("transparent"))
                self._record_status_change("conflict", "approved")

    def _approve_row(self, fp: str):
        row = self._row_for(fp)
        if row is None:
            return
        si = self.table.item(row, self.S_COL)
        if not si:
            return
        old = si.data(Qt.ItemDataRole.UserRole)
        if old in ("error", "applied", "pending", "conflict"):
            return
        ti = self.table.item(row, self.TRANS_COL)
        if ti:
            valid, _ = validate_manual_filename(ti.text())
            if not valid:
                return
        self.table.blockSignals(True)
        try:
            si.setText("✓")
            si.setForeground(QColor("#10b981"))
            si.setData(Qt.ItemDataRole.UserRole, "approved")
            si.setToolTip("Approved for rename")
            self._record_status_change(old, "approved")
            self._recheck_all_conflicts_in_folder(_norm_folder(fp))
        finally:
            self.table.blockSignals(False)
        self._apply_filter(self._filter.currentText())

    def _reject_row(self, fp: str):
        row = self._row_for(fp)
        if row is None:
            return
        si = self.table.item(row, self.S_COL)
        if not si:
            return
        old = si.data(Qt.ItemDataRole.UserRole)
        if old in ("applied", "error", "pending", "rejected"):
            return
        self.table.blockSignals(True)
        try:
            si.setText("✕")
            si.setForeground(QColor("#ef4444"))
            si.setData(Qt.ItemDataRole.UserRole, "rejected")
            si.setToolTip("Skipped — will not be renamed")
            ti = self.table.item(row, self.TRANS_COL)
            if ti:
                ti.setBackground(QColor("transparent"))
            self._record_status_change(old, "rejected")
            self._recheck_all_conflicts_in_folder(_norm_folder(fp))
        finally:
            self.table.blockSignals(False)
        self._apply_filter(self._filter.currentText())

    def _approve_all(self):
        dirty_folders: set[str] = set()
        self.table.blockSignals(True)
        try:
            for row in range(self.table.rowCount()):
                si = self.table.item(row, self.S_COL)
                oi = self.table.item(row, self.ORIG_COL)
                ti = self.table.item(row, self.TRANS_COL)
                if not si or not oi or not ti:
                    continue
                old = si.data(Qt.ItemDataRole.UserRole)
                if old in ("error", "applied", "pending", "conflict", "approved"):
                    continue
                valid, _ = validate_manual_filename(ti.text())
                if not valid:
                    continue
                si.setText("✓")
                si.setForeground(QColor("#10b981"))
                si.setData(Qt.ItemDataRole.UserRole, "approved")
                si.setToolTip("Approved for rename")
                self._record_status_change(old, "approved")
                fp = oi.data(Qt.ItemDataRole.UserRole)
                if fp:
                    dirty_folders.add(_norm_folder(fp))
            for folder in dirty_folders:
                self._recheck_all_conflicts_in_folder(folder)
        finally:
            self.table.blockSignals(False)
        self._apply_filter(self._filter.currentText())

    def _reject_all(self):
        self.table.blockSignals(True)
        try:
            for row in range(self.table.rowCount()):
                si = self.table.item(row, self.S_COL)
                ti = self.table.item(row, self.TRANS_COL)
                if not si:
                    continue
                old = si.data(Qt.ItemDataRole.UserRole)
                if old in ("applied", "error", "pending", "rejected"):
                    continue
                si.setText("✕")
                si.setForeground(QColor("#ef4444"))
                si.setData(Qt.ItemDataRole.UserRole, "rejected")
                si.setToolTip("Skipped — will not be renamed")
                if ti:
                    ti.setBackground(QColor("transparent"))
                self._record_status_change(old, "rejected")
        finally:
            self.table.blockSignals(False)
        self._apply_filter(self._filter.currentText())

    def _on_search_changed(self, text: str):
        self._search_text = text.strip().casefold()
        self._on_filter_changed(self._filter.currentText())

    def _on_filter_changed(self, text: str):
        self.table.setUpdatesEnabled(False)
        try:
            self._apply_filter(text)
        finally:
            self.table.setUpdatesEnabled(True)

    def _apply_filter(self, text: str):
        status_map = {
            "Approved": "approved",
            "Errors": "error",
            "Conflicts": "conflict",
            "Pending": "pending",
        }
        want = status_map.get(text, "")
        query = self._search_text
        for row in range(self.table.rowCount()):
            si = self.table.item(row, self.S_COL)
            oi = self.table.item(row, self.ORIG_COL)
            ti = self.table.item(row, self.TRANS_COL)
            status = si.data(Qt.ItemDataRole.UserRole) if si else ""
            length_state = filename_length_state(ti.text()) if ti else ""
            if text == "Char Near Limit":
                hide = length_state != "near_limit"
            elif text == "Char Exceeds Limit":
                hide = length_state != "exceeds_limit"
            elif text == "Issues":
                hide = status not in ("error", "conflict", "pending")
            else:
                hide = text != "All" and status != want
            if not hide and query:
                orig_text = oi.text().casefold() if oi else ""
                trans_text = ti.text().casefold() if ti else ""
                if query not in orig_text and query not in trans_text:
                    hide = True
            self.table.setRowHidden(row, hide)
