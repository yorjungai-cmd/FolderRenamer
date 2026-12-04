import os
import pytest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")


@pytest.mark.parametrize('outcome', ['success', 'error', 'stop'])
def test_translation_releases_worker_and_restores_actions(outcome, mocker, tmp_path):
    from threading import Event
    from PyQt6.QtWidgets import QApplication
    from config import AppConfig
    from ui.main_window import MainWindow

    app = QApplication.instance() or QApplication([])
    window = MainWindow(AppConfig(provider='openrouter', batch_delay_ms=0, check_updates_on_startup=False))
    entered, release = Event(), Event()

    class Provider:
        def translate(self, texts):
            entered.set()
            if not release.wait(3):
                raise RuntimeError('Test provider timed out')
            if outcome == 'error':
                raise RuntimeError('API failed')
            return ['Translated title'] * len(texts)

    mocker.patch.object(window, '_get_provider', return_value=Provider())
    for i in range(6 if outcome == 'stop' else 42):
        path = tmp_path / f'日本語{i}.mp4'
        path.write_text('x')
        window.file_queue.add_file(str(path))
    assert not window.progress_bar._btn_stop.isEnabled()
    window._on_translate_all()
    worker = window._translation_worker
    try:
        assert entered.wait(3)
        assert window.progress_bar._btn_stop.isEnabled()
        assert not window.progress_bar._btn_stop.isHidden()
        assert window.progress_bar._btn_apply.isHidden()
        assert not window.btn_translate.isEnabled()
        assert not window.progress_bar._btn_apply.isEnabled()
        if outcome == 'stop':
            window.progress_bar._btn_stop.click()
    finally:
        release.set()
        assert worker.wait(3000)
        app.processEvents()
    assert window._translation_worker is None
    assert window.btn_translate.isEnabled()
    assert not window.progress_bar._btn_stop.isEnabled()
    assert window.progress_bar._btn_stop.isHidden()
    assert not window.progress_bar._btn_apply.isHidden()
    assert window.progress_bar._eta_lbl.text() == ''
    assert window.progress_bar._btn_apply.isEnabled() == (outcome != 'error')
    assert str(window.preview.approved_count) in window.progress_bar._btn_apply.text()
    if outcome == 'stop':
        assert len(window.file_queue.get_pending_files()) == 1
    # A new run can start after completion, an API error, or cancellation.
    window._on_clear()
    new_path = tmp_path / '次のファイル.mp4'
    new_path.write_text('x')
    window.file_queue.add_file(str(new_path))
    window._on_translate_all()
    second_worker = window._translation_worker
    assert second_worker is not None
    assert second_worker.wait(3000)
    app.processEvents()
    assert window._translation_worker is None


def test_footer_fits_short_screen_and_apply_tracks_approval(mocker, tmp_path):
    from types import SimpleNamespace
    from pathlib import Path
    from PyQt6.QtCore import QRect
    from PyQt6.QtWidgets import QApplication
    from config import AppConfig
    from ui.main_window import MainWindow

    app = QApplication.instance() or QApplication([])
    previous_style = app.styleSheet()
    app.setStyleSheet(Path('resources/styles.qss').read_text(encoding='utf-8'))
    available = QRect(0, 0, 1280, 650)
    mocker.patch.object(MainWindow, 'screen', return_value=SimpleNamespace(availableGeometry=lambda: available))
    window = MainWindow(AppConfig(check_updates_on_startup=False))
    try:
        window.show()
        app.processEvents()
        assert window.width() <= available.width()
        assert window.frameGeometry().height() <= available.height()
        action = window.progress_bar._btn_apply
        assert action.isVisible()
        assert not window.progress_bar._btn_stop.isVisible()
        assert window.rect().contains(QRect(action.mapTo(window, action.rect().topLeft()), action.size()))
        assert not action.isEnabled()
        source = tmp_path / 'original.mp4'
        source.write_bytes(b'unchanged content')
        window.preview.add_row(str(source), source.name)
        window.preview.set_translated(str(source), 'translated.mp4')
        assert action.isEnabled()
        assert action.text() == '✓ Apply Approved (1)'
        window.preview._reject_all()
        assert not action.isEnabled()
        window.preview._approve_all()
        assert action.isEnabled()
        mocker.patch('ui.main_window.save_session')
        mocker.patch('ui.main_window.QMessageBox.information')
        action.click()
        assert not source.exists()
        assert (tmp_path / 'translated.mp4').read_bytes() == b'unchanged content'
        assert not action.isEnabled()
        assert action.text() == '✓ Apply Approved (0)'
    finally:
        window.close()
        app.setStyleSheet(previous_style)


def test_fast_scan_cleans_up_worker(tmp_path):
    from PyQt6.QtWidgets import QApplication
    from config import AppConfig
    from ui.main_window import MainWindow

    app = QApplication.instance() or QApplication([])
    window = MainWindow(AppConfig(check_updates_on_startup=False))
    source = tmp_path / 'video.mp4'
    source.write_text('x')
    window._start_scan([str(tmp_path)])
    worker = window._scan_workers[0]
    assert worker.wait(3000)
    app.processEvents()
    assert window._scan_workers == []
    assert window.file_queue.get_all_files() == [str(source)]


def test_main_window_title_includes_app_version():
    from PyQt6.QtWidgets import QApplication
    from app_metadata import APP_VERSION
    from config import AppConfig
    from ui.main_window import MainWindow

    app = QApplication.instance() or QApplication([])
    window = MainWindow(AppConfig(check_updates_on_startup=False))

    assert window.windowTitle() == f"Folder File Renamer v{APP_VERSION}"


def test_set_application_icon_loads_existing_resource(tmp_path):
    from PyQt6.QtWidgets import QApplication
    from main import set_application_icon

    app = QApplication.instance() or QApplication([])
    source_icon = os.path.join(
        os.path.dirname(__file__), "..", "resources", "icon.ico"
    )
    icon_path = tmp_path / "icon.ico"
    with open(source_icon, "rb") as source:
        icon_path.write_bytes(source.read())

    assert set_application_icon(app, icon_path) is True
    assert app.windowIcon().isNull() is False


def test_set_application_icon_ignores_missing_resource(tmp_path):
    from PyQt6.QtWidgets import QApplication
    from main import set_application_icon

    app = QApplication.instance() or QApplication([])

    assert set_application_icon(app, tmp_path / "missing.ico") is False


def test_run_shell_command_calls_shell_rename(mocker, tmp_path):
    from main import run_shell_command

    first = tmp_path / "first.mp4"
    second = tmp_path / "second.cbz"
    shell_rename = mocker.patch("core.shell_rename.shell_rename_paths", return_value=[first, second])

    assert run_shell_command(["app", "--shell-rename", str(first), str(second)]) == 0
    shell_rename.assert_called_once_with([str(first), str(second)])


def test_run_shell_command_reports_shell_rename_error(mocker, tmp_path):
    from main import run_shell_command

    mocker.patch("core.shell_rename.shell_rename_path", side_effect=RuntimeError("boom"))
    show_error = mocker.patch("main.show_shell_error")

    assert run_shell_command(["app", "--shell-rename", str(tmp_path / "file.mp4")]) == 1
    show_error.assert_called_once_with("boom")


def test_run_shell_command_reports_missing_file_argument(mocker):
    from main import run_shell_command

    show_error = mocker.patch("main.show_shell_error")

    assert run_shell_command(["app", "--shell-rename"]) == 2
    show_error.assert_called_once()


def test_scan_filename_issues_populates_preview(tmp_path):
    from PyQt6.QtWidgets import QApplication
    from config import AppConfig
    from ui.main_window import MainWindow

    app = QApplication.instance() or QApplication([])
    window = MainWindow(AppConfig(check_updates_on_startup=False))
    bad = tmp_path / "bad  name.cbz"
    bad.write_text("x")
    window.file_queue.add_file(str(bad))

    window._on_scan_filename_issues()

    assert window.preview.table.rowCount() == 1
    assert window.preview.get_approved_renames() == [(str(bad), "bad name.cbz")]
    row = window.preview._row_map[str(bad)]
    assert "Repeated spaces" in window.preview.table.item(row, window.preview.ORIG_COL).toolTip()


def test_scan_filename_issues_resets_stale_filter(tmp_path):
    from PyQt6.QtWidgets import QApplication
    from config import AppConfig
    from ui.main_window import MainWindow

    app = QApplication.instance() or QApplication([])
    window = MainWindow(AppConfig(check_updates_on_startup=False))
    bad = tmp_path / "bad  name.cbz"
    bad.write_text("x")
    window.file_queue.add_file(str(bad))

    window.preview._filter.setCurrentText("Issues")
    window._on_scan_filename_issues()

    row = window.preview._row_map[str(bad)]
    assert window.preview._filter.currentText() == "All"
    assert window.preview.table.isRowHidden(row) is False


def test_settings_saves_quick_fix_options():
    from PyQt6.QtWidgets import QApplication
    from config import AppConfig
    from ui.settings_dialog import SettingsDialog

    app = QApplication.instance() or QApplication([])
    cfg = AppConfig(check_updates_on_startup=False)
    dlg = SettingsDialog(cfg)

    dlg._qf["remove_trailing_tags"].setChecked(True)
    dlg._qf["fix_emoji"].setChecked(False)
    dlg._save()

    assert cfg.quick_fix.remove_trailing_tags is True
    assert cfg.quick_fix.fix_emoji is False


def test_quick_fix_does_not_apply_stale_translation_preview(mocker, tmp_path):
    from PyQt6.QtWidgets import QApplication, QMessageBox
    from config import AppConfig
    from ui.main_window import MainWindow

    app = QApplication.instance() or QApplication([])
    window = MainWindow(AppConfig(check_updates_on_startup=False))
    src = tmp_path / "clean.mp4"
    src.write_text("x")
    window.file_queue.add_file(str(src))
    # Simulate an existing translation preview with an approved rename
    window._preview_mode = "translate"
    window.preview.add_row(str(src), src.name)
    window.preview.set_translated(str(src), "translated.mp4")

    mocker.patch("ui.main_window.QMessageBox.information")
    apply_spy = mocker.spy(window, "_on_apply")

    window._on_quick_fix()

    # Because mode was "translate" and file has no filename issues, Quick Fix must NOT apply translations!
    assert apply_spy.call_count == 0
    assert src.exists()
    assert not (tmp_path / "translated.mp4").exists()


def test_settings_dialog_saves_timing_and_tests_async(mocker):
    from PyQt6.QtWidgets import QApplication
    from config import AppConfig
    from ui.settings_dialog import SettingsDialog

    app = QApplication.instance() or QApplication([])
    cfg = AppConfig(check_updates_on_startup=False)
    dlg = SettingsDialog(cfg)
    dlg._dk.setText("key:fx")
    dlg._batch_delay.setValue(350)
    dlg._request_timeout.setValue(45)

    mocker.patch(
        "ui.settings_dialog.DeepLProvider.test_connection",
        return_value={"ok": True, "message": "Connected", "quota": "100 remaining"},
    )
    dlg._test_deepl()
    for w in list(dlg._api_workers):
        assert w.wait(3000)
    app.processEvents()

    assert "Connected" in dlg._ds.text()
    dlg._save()
    assert cfg.batch_delay_ms == 350
    assert cfg.request_timeout_s == 45


def test_history_dialog_shows_reverted_and_blocked_states(tmp_path):
    from PyQt6.QtWidgets import QApplication
    from core.session_store import save_session
    from ui.history_dialog import HistoryDialog

    app = QApplication.instance() or QApplication([])
    old_f = tmp_path / "old.mp4"
    new_f = tmp_path / "new.mp4"
    old_f.write_text("existing")
    new_f.write_text("renamed")
    save_session({
        "timestamp": "2026-12-01T10:00:00",
        "provider": "deepl",
        "files": [{"old_path": str(old_f), "new_path": str(new_f), "status": "renamed"}],
        "stats": {"renamed": 1, "failed": 0},
    })

    dlg = HistoryDialog()
    assert dlg._sl.count() == 1
    assert dlg._b_rev.isEnabled() is False
    assert "original filename already exists" in dlg._wl.text()
