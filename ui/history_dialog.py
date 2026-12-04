import os
from PyQt6.QtWidgets import (
    QDialog, QVBoxLayout, QHBoxLayout, QSplitter, QWidget,
    QListWidget, QListWidgetItem, QTableWidget, QTableWidgetItem,
    QPushButton, QLabel, QHeaderView, QMessageBox
)
from PyQt6.QtCore import Qt
from PyQt6.QtGui import QColor
from core.session_store import list_sessions, load_session, revert_session


def _same_path(a: str, b: str) -> bool:
    return os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


class HistoryDialog(QDialog):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Rename History")
        self.resize(780, 520)
        self._sessions = list_sessions()
        self._current_path: str | None = None
        self.reverted_pairs: list[tuple[str, str]] = []
        self._build_ui()
        self._populate()

    def _build_ui(self):
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)

        hdr = QWidget()
        hl = QHBoxLayout(hdr)
        hl.setContentsMargins(16, 12, 16, 10)
        title = QLabel("🕒  Rename History")
        title.setStyleSheet("font-size:15px;font-weight:600;color:#111827;")
        hl.addWidget(title)
        hl.addStretch()
        layout.addWidget(hdr)

        sp = QSplitter(Qt.Orientation.Horizontal)

        left = QWidget()
        lv = QVBoxLayout(left)
        lv.setContentsMargins(0, 0, 0, 0)
        lv.setSpacing(0)
        lhdr = QLabel("Past Sessions")
        lhdr.setObjectName("header")
        lhdr.setContentsMargins(12, 6, 12, 6)
        lv.addWidget(lhdr)
        self._sl = QListWidget()
        self._sl.currentRowChanged.connect(self._on_row)
        lv.addWidget(self._sl)
        sp.addWidget(left)

        right = QWidget()
        rv = QVBoxLayout(right)
        rv.setContentsMargins(0, 0, 0, 0)
        rv.setSpacing(0)
        self._dh = QLabel("")
        self._dh.setObjectName("header")
        self._dh.setContentsMargins(12, 6, 12, 6)
        rv.addWidget(self._dh)
        self._wl = QLabel("")
        self._wl.setStyleSheet(
            "background:#fffbeb;color:#92400e;padding:6px 12px;border-bottom:1px solid #fcd34d;"
        )
        self._wl.setVisible(False)
        rv.addWidget(self._wl)
        self._dt = QTableWidget()
        self._dt.setColumnCount(3)
        self._dt.setHorizontalHeaderLabels(["", "Current Name → restore to", "Original Name"])
        h = self._dt.horizontalHeader()
        h.setSectionResizeMode(0, QHeaderView.ResizeMode.Fixed)
        h.setSectionResizeMode(1, QHeaderView.ResizeMode.Stretch)
        h.setSectionResizeMode(2, QHeaderView.ResizeMode.Stretch)
        self._dt.setColumnWidth(0, 24)
        self._dt.verticalHeader().setVisible(False)
        self._dt.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)
        rv.addWidget(self._dt)
        sp.addWidget(right)
        sp.setSizes([240, 540])
        layout.addWidget(sp, stretch=1)

        footer = QWidget()
        footer.setObjectName("dialog-footer")
        fl = QHBoxLayout(footer)
        fl.setContentsMargins(16, 10, 16, 10)
        hint = QLabel("Reverting restores original filenames without overwriting existing files.")
        hint.setStyleSheet("color:#9ca3af;font-size:10px;")
        fl.addWidget(hint)
        fl.addStretch()
        b_cancel = QPushButton("Close")
        b_cancel.clicked.connect(self.reject)
        self._b_rev = QPushButton("↺ Revert")
        self._b_rev.setObjectName("btn-danger")
        self._b_rev.setEnabled(False)
        self._b_rev.clicked.connect(self._do_revert)
        fl.addWidget(b_cancel)
        fl.addWidget(self._b_rev)
        layout.addWidget(footer)

    def _populate(self):
        for s in self._sessions:
            stats = s.get("stats", {})
            renamed = stats.get("renamed", len(s.get("files", [])))
            ts = s.get("timestamp", "")[:16].replace("T", ", ")
            suffix = " (reverted)" if s.get("reverted") else ""
            item = QListWidgetItem(f"{ts}{suffix}\n{renamed} files renamed")
            if s.get("reverted"):
                item.setForeground(QColor("#9ca3af"))
            item.setData(Qt.ItemDataRole.UserRole, s["path"])
            self._sl.addItem(item)
        if self._sessions:
            self._sl.setCurrentRow(0)

    def _on_row(self, row: int):
        if row < 0 or row >= len(self._sessions):
            return
        s = self._sessions[row]
        self._current_path = s["path"]
        files = s.get("files", [])
        renamed = [f for f in files if f.get("status") == "renamed"]

        already_reverted = 0
        missing = 0
        blocked = 0
        revertible = 0
        row_states: list[tuple[dict, str]] = []
        for entry in renamed:
            if entry.get("revert_status") == "reverted":
                already_reverted += 1
                row_states.append((entry, "reverted"))
                continue
            new_p = entry.get("new_path", "")
            old_p = entry.get("old_path", "")
            if not os.path.exists(new_p):
                missing += 1
                row_states.append((entry, "missing"))
            elif os.path.exists(old_p) and not _same_path(old_p, new_p):
                blocked += 1
                row_states.append((entry, "blocked"))
            else:
                revertible += 1
                row_states.append((entry, "ready"))

        warnings = []
        if already_reverted:
            warnings.append(f"{already_reverted} already reverted")
        if missing:
            warnings.append(f"{missing} moved/deleted (will be skipped)")
        if blocked:
            warnings.append(f"{blocked} blocked because original filename already exists")
        if warnings:
            self._wl.setText("⚠  " + " · ".join(warnings))
            self._wl.setVisible(True)
        else:
            self._wl.setVisible(False)

        ts = s.get("timestamp", "")[:16].replace("T", " ")
        prov = s.get("provider", "").upper()
        self._dh.setText(f"{ts}  ·  {len(renamed)} files  ·  {prov}")
        self._dt.setRowCount(0)
        for entry, state in row_states[:300]:
            r = self._dt.rowCount()
            self._dt.insertRow(r)
            new_p = entry.get("new_path", "")
            old_p = entry.get("old_path", "")
            icon_text, icon_color, tip = {
                "ready": ("✓", "#10b981", "Ready to revert"),
                "reverted": ("↺", "#6366f1", "Already reverted"),
                "missing": ("⚠", "#f59e0b", "File moved or deleted"),
                "blocked": ("⛔", "#ef4444", "Original filename already exists on disk"),
            }[state]
            icon = QTableWidgetItem(icon_text)
            icon.setTextAlignment(Qt.AlignmentFlag.AlignCenter)
            icon.setForeground(QColor(icon_color))
            icon.setToolTip(tip)
            active = state == "ready"
            cur = QTableWidgetItem(os.path.basename(new_p))
            cur.setForeground(QColor("#6b7280" if active else "#d1d5db"))
            orig = QTableWidgetItem(os.path.basename(old_p))
            orig.setForeground(QColor("#111827" if active else "#9ca3af"))
            self._dt.setItem(r, 0, icon)
            self._dt.setItem(r, 1, cur)
            self._dt.setItem(r, 2, orig)
        if len(row_states) > 300:
            r = self._dt.rowCount()
            self._dt.insertRow(r)
            more = QTableWidgetItem(f"… {len(row_states) - 300} more files")
            more.setForeground(QColor("#9ca3af"))
            self._dt.setItem(r, 1, more)
        self._b_rev.setText(f"↺ Revert {revertible} File{'s' if revertible != 1 else ''}")
        self._b_rev.setEnabled(revertible > 0)

    def _do_revert(self):
        if not self._current_path:
            return
        reply = QMessageBox.question(
            self, "Confirm Revert",
            "Rename files back to their original names?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
        )
        if reply != QMessageBox.StandardButton.Yes:
            return
        result = revert_session(self._current_path)
        updated = load_session(self._current_path)
        self.reverted_pairs = [
            (e["new_path"], e["old_path"])
            for e in updated.get("files", [])
            if e.get("revert_status") == "reverted"
        ]
        QMessageBox.information(
            self, "Revert Complete",
            f"Reverted: {result['reverted']}\n"
            f"Skipped (not found / already reverted): {result['skipped']}\n"
            f"Failed: {result['failed']}",
        )
        self.accept()
