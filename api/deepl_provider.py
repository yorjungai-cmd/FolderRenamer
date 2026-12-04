from typing import List

import httpx

from .base_provider import BaseProvider, request_with_retry

FREE_BASE = "https://api-free.deepl.com/v2"
PRO_BASE = "https://api.deepl.com/v2"
MAX_TEXTS_PER_REQUEST = 50
MAX_BYTES_PER_REQUEST = 100 * 1024  # Safe margin under DeepL's 128 KiB body limit


def _chunk_texts(texts: List[str]) -> List[List[str]]:
    chunks: List[List[str]] = []
    current: List[str] = []
    current_bytes = 0
    for text in texts:
        size = len(text.encode("utf-8"))
        if current and (
            len(current) >= MAX_TEXTS_PER_REQUEST
            or current_bytes + size > MAX_BYTES_PER_REQUEST
        ):
            chunks.append(current)
            current = []
            current_bytes = 0
        current.append(text)
        current_bytes += size
    if current:
        chunks.append(current)
    return chunks


class DeepLProvider(BaseProvider):
    def __init__(self, api_key: str, timeout: int = 30, client: httpx.Client | None = None):
        self.api_key = api_key
        self.timeout = timeout
        self.base_url = FREE_BASE if api_key.endswith(":fx") else PRO_BASE
        self._owns_client = client is None
        self._client = client or httpx.Client(timeout=timeout)

    def _headers(self):
        return {"Authorization": f"DeepL-Auth-Key {self.api_key}"}

    def translate(self, texts: List[str]) -> List[str]:
        if not texts:
            return []
        results: List[str] = []
        for chunk in _chunk_texts(texts):
            r = request_with_retry(
                lambda c=chunk: self._client.post(
                    f"{self.base_url}/translate",
                    headers=self._headers(),
                    json={"text": c, "target_lang": "EN"},
                    timeout=self.timeout,
                )
            )
            results.extend(t["text"] for t in r.json()["translations"])
        return results

    def test_connection(self) -> dict:
        try:
            r = request_with_retry(
                lambda: self._client.get(
                    f"{self.base_url}/usage",
                    headers=self._headers(),
                    timeout=self.timeout,
                ),
                max_retries=1,
            )
            d = r.json()
            used, limit = d.get("character_count", 0), d.get("character_limit", 0)
            return {
                "ok": True,
                "message": "Connected",
                "quota": f"{limit - used:,} / {limit:,} chars remaining",
            }
        except httpx.HTTPStatusError as e:
            return {"ok": False, "message": f"HTTP {e.response.status_code}", "quota": None}
        except Exception as e:
            return {"ok": False, "message": str(e), "quota": None}

    def close(self) -> None:
        if self._owns_client and self._client is not None:
            self._client.close()
