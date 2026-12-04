import os
import pytest
from core.rename_engine import (
    check_conflicts, check_missing_sources, apply_renames, safe_filename_length
)

def test_no_conflicts():
    renames = [("a.mp4", "b.mp4"), ("c.mp4", "d.mp4")]
    assert check_conflicts(renames) == []

def test_detects_conflict():
    renames = [("a.mp4", "same.mp4"), ("b.mp4", "same.mp4")]
    assert "same.mp4" in check_conflicts(renames)

def test_missing_source(tmp_path):
    missing = str(tmp_path / "gone.mp4")
    existing = str(tmp_path / "here.mp4")
    (tmp_path / "here.mp4").write_text("")
    result = check_missing_sources([(missing, "x"), (existing, "y")])
    assert missing in result
    assert existing not in result

def test_apply_renames_success(tmp_path):
    src = tmp_path / "old.mp4"
    src.write_text("data")
    dst = str(tmp_path / "new.mp4")
    results = apply_renames([(str(src), dst)])
    assert results[0]["status"] == "renamed"
    assert os.path.exists(dst)
    assert not src.exists()

def test_apply_renames_failure(tmp_path):
    results = apply_renames([(str(tmp_path / "nope.mp4"), str(tmp_path / "x.mp4"))])
    assert results[0]["status"] == "failed"
    assert results[0]["error"] is not None

def test_safe_filename_length_short():
    assert safe_filename_length("short", ".mp4") == "short"


@pytest.mark.parametrize('stem,limit,expected', [
    ('honestly said', 11, 'honestly'),
    ('My Long Story About Things 1-3', 20, 'My Long Story 1-3'),
    ('Some Title Here Ch.1-6', 15, 'Some Ch.1-6'),
    ('Diary of Mine 1 to 4', 15, 'Diary of 1 to 4'),
    ('Title [Artist (Circle Name)] End', 20, 'Title'),
    ('Ano Hi honestly said that day (2)', 20, 'Ano Hi honestly (2)'),
])
def test_smart_trim_preserves_words_volumes_and_brackets(stem, limit, expected):
    assert safe_filename_length(stem, '.cbz', max_chars=limit) == expected


def test_smart_trim_multibyte_limits_and_extension_budget():
    stem = '日本語' * 100 + ' Vol. 12'
    result = safe_filename_length(stem, '.cbz')
    assert len((result + '.cbz').encode('utf-8')) <= 255
    assert result.endswith('Vol. 12')
    assert safe_filename_length('title', '.extension', max_bytes=3) == ''

def test_safe_filename_length_truncates():
    long_stem = "a" * 300
    result = safe_filename_length(long_stem, ".mp4")
    assert len((result + ".mp4").encode("utf-8")) <= 255

def test_check_filesystem_conflicts(tmp_path):
    from core.rename_engine import check_filesystem_conflicts
    existing = str(tmp_path / "exists.mp4")
    (tmp_path / "exists.mp4").write_text("")
    src = str(tmp_path / "source.mp4")
    result = check_filesystem_conflicts([(src, existing)])
    assert existing in result

def test_check_filesystem_conflicts_same_file(tmp_path):
    from core.rename_engine import check_filesystem_conflicts
    f = str(tmp_path / "same.mp4")
    (tmp_path / "same.mp4").write_text("")
    # Renaming a file to itself should NOT be flagged
    result = check_filesystem_conflicts([(f, f)])
    assert result == []


def test_case_insensitive_conflicts_and_case_only_rename(tmp_path):
    import sys
    from core.rename_engine import check_filesystem_conflicts, trim_stem

    if sys.platform == "win32":
        assert len(check_conflicts([(str(tmp_path / "a.mp4"), str(tmp_path / "Foo.mp4")),
                                    (str(tmp_path / "b.mp4"), str(tmp_path / "foo.mp4"))])) == 1
        src = tmp_path / "case.mp4"
        src.write_text("hello")
        dst = tmp_path / "Case.mp4"
        assert check_filesystem_conflicts([(str(src), str(dst))]) == []
        results = apply_renames([(str(src), str(dst))])
        assert results[0]["status"] == "renamed"
        assert os.listdir(tmp_path) == ["Case.mp4"]

    trimmed = trim_stem("Very Long Title Here (my part 2)", 20)
    assert ")" not in trimmed or "(" in trimmed


def test_apply_renames_handles_swap_and_chain(tmp_path):
    from core.rename_engine import check_filesystem_conflicts

    a = tmp_path / "a.mp4"
    b = tmp_path / "b.mp4"
    a.write_text("from-a")
    b.write_text("from-b")
    pairs = [(str(a), str(b)), (str(b), str(a))]

    assert check_filesystem_conflicts(pairs) == []
    results = apply_renames(pairs)
    assert all(r["status"] == "renamed" for r in results)
    assert a.read_text() == "from-b"
    assert b.read_text() == "from-a"
