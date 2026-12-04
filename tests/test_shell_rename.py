from pathlib import Path

import pytest

from config import AppConfig, SanitizationConfig
from core.shell_rename import (
    ShellRenameError,
    build_shell_rename_target,
    shell_rename_path,
    shell_rename_paths,
)


class FakeProvider:
    def translate(self, texts):
        return ["Tanaka Miku" if text == "田中美久" else text for text in texts]


def test_build_shell_rename_target_translates_sanitizes_and_trims(tmp_path):
    source = tmp_path / "SSIS-123 田中美久:file.mp4"
    source.write_text("x")
    cfg = AppConfig(
        file_extensions=[".mp4"],
        max_filename_chars=18,
        sanitization=SanitizationConfig(remove_illegal=True),
    )

    target = build_shell_rename_target(source, cfg, FakeProvider())

    assert target.name == "SSIS-123 Tanaka.mp4"


def test_shell_rename_adds_suffix_when_target_exists(tmp_path):
    source = tmp_path / "田中美久.mp4"
    source.write_text("x")
    (tmp_path / "Tanaka Miku.mp4").write_text("existing")
    cfg = AppConfig(file_extensions=[".mp4"])

    renamed = shell_rename_path(str(source), cfg, FakeProvider())

    assert renamed == tmp_path / "Tanaka Miku_2.mp4"
    assert renamed.read_text() == "x"
    assert not source.exists()


def test_shell_rename_can_sanitize_without_api_when_no_japanese(tmp_path):
    source = tmp_path / "bad  name.cbz"
    source.write_text("x")
    cfg = AppConfig(
        file_extensions=[".cbz"],
        sanitization=SanitizationConfig(collapse_spaces=True),
    )

    renamed = shell_rename_path(str(source), cfg)

    assert renamed == tmp_path / "bad name.cbz"


def test_shell_rename_rejects_unsupported_extension(tmp_path):
    source = tmp_path / "田中美久.txt"
    source.write_text("x")

    with pytest.raises(ShellRenameError):
        shell_rename_path(str(source), AppConfig(file_extensions=[".mp4"]), FakeProvider())


def test_shell_rename_paths_handles_multiple_files(tmp_path):
    first = tmp_path / "田中美久.mp4"
    second = tmp_path / "bad  name.cbz"
    first.write_text("a")
    second.write_text("b")
    cfg = AppConfig(
        file_extensions=[".mp4", ".cbz"],
        sanitization=SanitizationConfig(collapse_spaces=True),
    )

    renamed = shell_rename_paths([str(first), str(second)], cfg, FakeProvider())

    assert renamed == [tmp_path / "Tanaka Miku.mp4", tmp_path / "bad name.cbz"]
    assert renamed[0].read_text() == "a"
    assert renamed[1].read_text() == "b"

    from core.session_store import list_sessions

    sessions = list_sessions()
    assert len(sessions) == 1
    assert sessions[0]["stats"]["renamed"] == 2


def test_shell_rename_paths_continues_after_error_and_records_successes(tmp_path):
    bad = tmp_path / "unsupported.txt"
    good = tmp_path / "田中美久.mp4"
    bad.write_text("skip")
    good.write_text("ok")
    cfg = AppConfig(file_extensions=[".mp4"])

    with pytest.raises(ShellRenameError):
        shell_rename_paths([str(bad), str(good)], cfg, FakeProvider())

    assert (tmp_path / "Tanaka Miku.mp4").read_text() == "ok"
