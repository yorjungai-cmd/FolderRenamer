from unittest.mock import MagicMock

import httpx


def _resp(json_data, status=200):
    m = MagicMock()
    m.status_code = status
    m.headers = {}
    m.json.return_value = json_data
    m.raise_for_status = MagicMock()
    if status >= 400:
        m.raise_for_status.side_effect = httpx.HTTPStatusError("err", request=MagicMock(), response=m)
    return m


def test_translate_parses_json_array(mocker):
    from api.openrouter_provider import OpenRouterProvider
    content = '["100 Days of Summer", "2nd Story"]'
    mocker.patch("httpx.Client.post", return_value=_resp({
        "choices": [{"message": {"content": content}}]
    }))
    p = OpenRouterProvider("key", "google/gemini-2.5-flash")
    try:
        result = p.translate(["百日", "二話"])
        assert result == ["100 Days of Summer", "2nd Story"]
    finally:
        p.close()


def test_translate_parses_numbered_lines_preserving_leading_digits_and_ignoring_preamble(mocker):
    from api.openrouter_provider import OpenRouterProvider
    content = "Here are the translations:\n1. 100 Days of Summer\n2. 2nd Story"
    mocker.patch("httpx.Client.post", return_value=_resp({
        "choices": [{"message": {"content": content}}]
    }))
    p = OpenRouterProvider("key", "google/gemini-2.5-flash")
    try:
        result = p.translate(["田中美久", "初めての撮影"])
        assert result == ["100 Days of Summer", "2nd Story"]
    finally:
        p.close()


def test_translate_handles_null_content_safely(mocker):
    from api.openrouter_provider import OpenRouterProvider
    mocker.patch("httpx.Client.post", return_value=_resp({
        "choices": [{"message": {"content": None}}]
    }))
    p = OpenRouterProvider("key", "model")
    try:
        assert p.translate(["orig1", "orig2"]) == ["orig1", "orig2"]
    finally:
        p.close()


def test_translate_pads_short_response(mocker):
    from api.openrouter_provider import OpenRouterProvider
    mocker.patch("httpx.Client.post", return_value=_resp({
        "choices": [{"message": {"content": "1. Only One"}}]
    }))
    p = OpenRouterProvider("key", "model")
    try:
        result = p.translate(["text1", "text2"])
        assert len(result) == 2
        assert result[0] == "Only One"
        assert result[1] == "text2"  # padded with original
    finally:
        p.close()


def test_list_models(mocker):
    from api.openrouter_provider import OpenRouterProvider
    mocker.patch("httpx.Client.get", return_value=_resp({
        "data": [{"id": "openai/gpt-4o"}, {"id": "anthropic/claude-3"}]
    }))
    p = OpenRouterProvider("key", "model")
    try:
        models = p.list_models()
        assert "openai/gpt-4o" in models
    finally:
        p.close()


def test_test_connection_validates_auth_key_and_lists_models(mocker):
    from api.openrouter_provider import OpenRouterProvider

    def fake_get(self, url, **kwargs):
        if url.endswith("/auth/key"):
            return _resp({"data": {"limit_remaining": 12.5}})
        return _resp({"data": [{"id": "m1"}, {"id": "m2"}]})

    mocker.patch("httpx.Client.get", autospec=True, side_effect=fake_get)
    p = OpenRouterProvider("key", "model")
    try:
        r = p.test_connection()
        assert r["ok"] is True
        assert "2 models" in r["message"]
        assert "$12.50" in (r["quota"] or "")
    finally:
        p.close()


def test_test_connection_rejects_invalid_key(mocker):
    from api.openrouter_provider import OpenRouterProvider

    mocker.patch("httpx.Client.get", return_value=_resp({"error": "Unauthorized"}, status=401))
    p = OpenRouterProvider("bad-key", "model")
    try:
        r = p.test_connection()
        assert r["ok"] is False
        assert "401" in r["message"]
    finally:
        p.close()
