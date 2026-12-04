import json, os, pytest
from unittest.mock import patch

def test_default_config():
    from config import AppConfig, SanitizationConfig
    cfg = AppConfig()
    assert cfg.provider == "deepl"
    assert cfg.batch_delay_ms == 200
    assert cfg.check_updates_on_startup is True
    assert cfg.sanitization.remove_illegal is True
    assert cfg.sanitization.remove_emoji is True
    assert ".mp4" in cfg.file_extensions
    assert ".cbz" in cfg.file_extensions
    assert ".cbr" in cfg.file_extensions

def test_load_migrates_old_default_file_extensions(tmp_path):
    from config import VIDEO_EXTENSIONS, AppConfig
    config_file = tmp_path / "config.json"
    config_file.write_text(json.dumps({"file_extensions": VIDEO_EXTENSIONS}), encoding="utf-8")
    with patch("config.CONFIG_FILE", str(config_file)):
        cfg = AppConfig.load()
        assert ".cbz" in cfg.file_extensions
        assert ".cbr" in cfg.file_extensions

def test_load_preserves_custom_file_extensions(tmp_path):
    from config import AppConfig
    config_file = tmp_path / "config.json"
    config_file.write_text(json.dumps({"file_extensions": [".mp4"]}), encoding="utf-8")
    with patch("config.CONFIG_FILE", str(config_file)):
        cfg = AppConfig.load()
        assert cfg.file_extensions == [".mp4"]

def test_save_and_load(tmp_path):
    from config import AppConfig, CONFIG_FILE, CONFIG_DIR
    with patch("config.CONFIG_DIR", str(tmp_path)), \
         patch("config.CONFIG_FILE", str(tmp_path / "config.json")):
        from config import AppConfig
        cfg = AppConfig()
        cfg.deepl_key = "test-key"
        cfg.quick_fix.remove_trailing_tags = True
        cfg.quick_fix.fix_emoji = False
        cfg.save()
        loaded = AppConfig.load()
        assert loaded.deepl_key == "test-key"
        assert loaded.quick_fix.remove_trailing_tags is True
        assert loaded.quick_fix.fix_emoji is False

def test_load_returns_default_on_missing_file(tmp_path):
    with patch("config.CONFIG_FILE", str(tmp_path / "nonexistent.json")):
        from config import AppConfig
        cfg = AppConfig.load()
        assert cfg.provider == "deepl"

def test_load_returns_default_on_corrupt_file(tmp_path):
    bad = tmp_path / "config.json"
    bad.write_text("not json")
    with patch("config.CONFIG_FILE", str(bad)):
        from config import AppConfig
        cfg = AppConfig.load()
        assert cfg.provider == "deepl"


def test_v2_config_preserves_video_only_extensions(tmp_path):
    from config import CONFIG_VERSION, VIDEO_EXTENSIONS, AppConfig
    config_file = tmp_path / "config.json"
    config_file.write_text(
        json.dumps({"config_version": CONFIG_VERSION, "file_extensions": VIDEO_EXTENSIONS}),
        encoding="utf-8",
    )
    with patch("config.CONFIG_FILE", str(config_file)):
        cfg = AppConfig.load()
        assert cfg.file_extensions == VIDEO_EXTENSIONS


def test_dpapi_protects_keys_on_windows_and_reads_legacy_plaintext(tmp_path):
    import sys
    from config import AppConfig

    config_file = tmp_path / "config.json"
    config_file.write_text(
        json.dumps({"deepl_key": "legacy-plain:fx", "sanitization": None, "quick_fix": None}),
        encoding="utf-8",
    )
    with patch("config.CONFIG_DIR", str(tmp_path)), patch("config.CONFIG_FILE", str(config_file)):
        loaded = AppConfig.load()
        assert loaded.deepl_key == "legacy-plain:fx"
        loaded.save()
        raw_text = config_file.read_text(encoding="utf-8")
        if sys.platform == "win32":
            assert "legacy-plain:fx" not in raw_text
            assert "dpapi:" in raw_text
        reloaded = AppConfig.load()
        assert reloaded.deepl_key == "legacy-plain:fx"
