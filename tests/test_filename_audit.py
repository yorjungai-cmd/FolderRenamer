from config import AppConfig, QuickFixConfig
from core.filename_audit import audit_paths, filename_problems, suggest_safe_filename


def test_detects_long_filename_and_suggests_short_name():
    cfg = AppConfig(max_filename_chars=20)
    name = "a" * 240 + ".cbz"

    assert "Long filename" in filename_problems(name)
    assert suggest_safe_filename(name, cfg) == "a" * 20 + ".cbz"


def test_detects_trailing_stem_space_and_dot():
    cfg = AppConfig()

    assert "Trailing space or dot" in filename_problems("name .mp4")
    assert suggest_safe_filename("name .mp4", cfg) == "name.mp4"


def test_detects_unreadable_characters():
    cfg = AppConfig()
    name = "bad\u200b\ue000🔥name.cbz"

    problems = filename_problems(name)

    assert "Control/format/private-use character" in problems
    assert "Emoji or pictograph" in problems
    assert suggest_safe_filename(name, cfg) == "badname.cbz"


def test_detects_fullwidth_and_repeated_spaces():
    cfg = AppConfig()
    name = "ｔｉｔｌｅ  name.cbr"

    assert "Compatibility/full-width character" in filename_problems(name)
    assert "Repeated spaces" in filename_problems(name)
    assert suggest_safe_filename(name, cfg) == "title name.cbr"


def test_detects_reserved_windows_name():
    cfg = AppConfig()

    assert "Reserved Windows name" in filename_problems("CON.mp4")
    assert suggest_safe_filename("CON.mp4", cfg) == "CON_.mp4"


def test_audit_paths_deduplicates_same_fixed_name(tmp_path):
    first = tmp_path / "bad  name.cbz"
    second = tmp_path / "bad   name.cbz"
    first.write_text("a")
    second.write_text("b")

    issues = audit_paths([str(first), str(second)], AppConfig())

    assert [i.fixed_name for i in issues] == ["bad name.cbz", "bad name_2.cbz"]


def test_audit_paths_deduplicates_case_insensitive_names(tmp_path):
    first = tmp_path / "bad  name.cbz"
    second = tmp_path / "BAD   NAME.cbz"
    first.write_text("a")
    second.write_text("b")

    issues = audit_paths([str(first), str(second)], AppConfig())

    assert [i.fixed_name for i in issues] == ["bad name.cbz", "BAD NAME_2.cbz"]


def test_trailing_tag_removal_is_optional():
    disabled = AppConfig()
    enabled = AppConfig(quick_fix=QuickFixConfig(remove_trailing_tags=True))

    assert suggest_safe_filename("comic (AI Generated).cbz", disabled) == "comic (AI Generated).cbz"
    assert "Trailing metadata tag" not in filename_problems("comic [Digital].cbz", disabled.quick_fix)
    assert suggest_safe_filename("comic (AI Generated).cbz", enabled) == "comic.cbz"
    assert suggest_safe_filename("comic [Digital].cbz", enabled) == "comic.cbz"
    assert suggest_safe_filename("comic (English).cbz", enabled) == "comic.cbz"
    assert suggest_safe_filename("comic [MTL).cbz", enabled) == "comic.cbz"
    assert "Trailing metadata tag" in filename_problems("comic [Digital].cbz", enabled.quick_fix)


def test_disabled_quick_fix_option_does_not_report_issue():
    cfg = AppConfig(quick_fix=QuickFixConfig(fix_repeated_spaces=False))

    assert audit_paths(["bad  name.cbz"], cfg) == []


def test_disabled_reserved_name_fix_is_respected():
    cfg = AppConfig(quick_fix=QuickFixConfig(fix_reserved_names=False))
    assert suggest_safe_filename('CON.mp4', cfg) == 'CON.mp4'


def test_quick_fix_smart_trim_keeps_chapter():
    cfg = AppConfig(max_filename_chars=15)
    assert suggest_safe_filename('Some Title Here Ch.1-6.cbz', cfg) == 'Some Ch.1-6.cbz'


def test_rename_apply_preserves_file_bytes(tmp_path):
    from core.rename_engine import apply_renames

    original = tmp_path / "bad  name.cbz"
    data = b"PK\x03\x04fake comic archive bytes"
    original.write_bytes(data)
    issue = audit_paths([str(original)], AppConfig())[0]

    result = apply_renames([(issue.path, str(tmp_path / issue.fixed_name))])

    assert result[0]["status"] == "renamed"
    assert (tmp_path / "bad name.cbz").read_bytes() == data


def test_disabled_trailing_dots_spaces_is_respected():
    cfg = AppConfig(quick_fix=QuickFixConfig(fix_trailing_dots_spaces=False))
    assert suggest_safe_filename("hello .mp4", cfg) == "hello .mp4"


def test_detects_multi_dot_reserved_name():
    assert "Reserved Windows name" in filename_problems("CON.backup.mp4")


def test_audit_paths_deduplicates_against_existing_clean_file(tmp_path):
    clean = tmp_path / "bad name.cbz"
    dirty = tmp_path / "bad  name.cbz"
    clean.write_text("existing")
    dirty.write_text("dirty")

    issues = audit_paths([str(clean), str(dirty)], AppConfig())

    assert len(issues) == 1
    assert issues[0].fixed_name == "bad name_2.cbz"
