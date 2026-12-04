# tests/conftest.py
# pythonpath = ["."] in pyproject.toml handles imports.
import pytest


@pytest.fixture(autouse=True)
def _isolate_appdata_paths(tmp_path, monkeypatch):
    """Prevent tests from reading or writing the user's real %APPDATA% directory."""
    import config
    import core.session_store as session_store

    app_dir = tmp_path / "_appdata_test"
    monkeypatch.setattr(config, "CONFIG_DIR", str(app_dir))
    monkeypatch.setattr(config, "CONFIG_FILE", str(app_dir / "config.json"))
    monkeypatch.setattr(session_store, "SESSIONS_DIR", str(app_dir / "sessions"))
