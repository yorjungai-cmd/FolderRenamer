from unittest.mock import MagicMock

import httpx


def _mock_response(json_data, status=200, headers=None):
    m = MagicMock()
    m.status_code = status
    m.headers = headers or {}
    m.json.return_value = json_data
    m.raise_for_status = MagicMock()
    if status >= 400:
        m.raise_for_status.side_effect = httpx.HTTPStatusError("err", request=MagicMock(), response=m)
    return m


def test_translate_batch(mocker):
    from api.deepl_provider import DeepLProvider
    mock_post = mocker.patch("httpx.Client.post", return_value=_mock_response({
        "translations": [{"text": "Hello"}, {"text": "World"}]
    }))
    p = DeepLProvider("testkey:fx")
    try:
        result = p.translate(["こんにちは", "世界"])
        assert result == ["Hello", "World"]
        call_json = mock_post.call_args.kwargs["json"]
        assert call_json["target_lang"] == "EN"
        assert call_json["text"] == ["こんにちは", "世界"]
    finally:
        p.close()


def test_translate_chunks_over_50_texts(mocker):
    from api.deepl_provider import DeepLProvider

    def fake_post(self, url, **kwargs):
        texts = kwargs["json"]["text"]
        assert len(texts) <= 50
        return _mock_response({"translations": [{"text": f"EN-{t}"} for t in texts]})

    mock_post = mocker.patch("httpx.Client.post", autospec=True, side_effect=fake_post)
    p = DeepLProvider("testkey:fx")
    try:
        inputs = [f"文{i}" for i in range(120)]
        result = p.translate(inputs)
        assert len(result) == 120
        assert result[0] == "EN-文0"
        assert result[-1] == "EN-文119"
        assert mock_post.call_count == 3
    finally:
        p.close()


def test_translate_retries_on_429(mocker):
    from api.deepl_provider import DeepLProvider

    mocker.patch("api.base_provider.time.sleep")
    mock_post = mocker.patch(
        "httpx.Client.post",
        side_effect=[
            _mock_response({}, status=429, headers={"Retry-After": "0"}),
            _mock_response({"translations": [{"text": "Recovered"}]}),
        ],
    )
    p = DeepLProvider("testkey:fx")
    try:
        assert p.translate(["テスト"]) == ["Recovered"]
        assert mock_post.call_count == 2
    finally:
        p.close()


def test_translate_empty_returns_empty(mocker):
    from api.deepl_provider import DeepLProvider
    p = DeepLProvider("testkey:fx")
    try:
        assert p.translate([]) == []
    finally:
        p.close()


def test_free_key_uses_free_url(mocker):
    from api.deepl_provider import DeepLProvider, FREE_BASE
    mock_post = mocker.patch("httpx.Client.post", return_value=_mock_response({"translations": [{"text": "x"}]}))
    p = DeepLProvider("mykey:fx")
    try:
        p.translate(["test"])
        assert FREE_BASE in mock_post.call_args.args[0]
    finally:
        p.close()


def test_pro_key_uses_pro_url(mocker):
    from api.deepl_provider import DeepLProvider, PRO_BASE
    mock_post = mocker.patch("httpx.Client.post", return_value=_mock_response({"translations": [{"text": "x"}]}))
    p = DeepLProvider("mykey-pro")
    try:
        p.translate(["test"])
        assert PRO_BASE in mock_post.call_args.args[0]
    finally:
        p.close()


def test_test_connection_ok(mocker):
    from api.deepl_provider import DeepLProvider
    mocker.patch("httpx.Client.get", return_value=_mock_response({
        "character_count": 12000, "character_limit": 500000
    }))
    p = DeepLProvider("testkey:fx")
    try:
        result = p.test_connection()
        assert result["ok"] is True
        assert "488,000" in result["quota"]
    finally:
        p.close()


def test_test_connection_fail(mocker):
    from api.deepl_provider import DeepLProvider
    mocker.patch("httpx.Client.get", side_effect=Exception("timeout"))
    p = DeepLProvider("testkey:fx")
    try:
        result = p.test_connection()
        assert result["ok"] is False
    finally:
        p.close()
