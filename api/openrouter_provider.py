import json
import re
from typing import List

import httpx

from .base_provider import BaseProvider, request_with_retry

BASE_URL = "https://openrouter.ai/api/v1"
SYSTEM_PROMPT = (
    "You are a filename translator. Translate each Japanese text segment to natural English. "
    "Preserve numbers, spacing, and structure. "
    "Return ONLY a JSON array of translated strings in the exact same order and length as the input, "
    "with no markdown fences or commentary."
)

_NUMBERED_LINE_RE = re.compile(r"^\s*(\d+)[.)：:]\s*(.*)$")
_CODE_FENCE_RE = re.compile(r"^\s*```(?:json)?\s*(.*?)\s*```\s*$", re.DOTALL | re.IGNORECASE)


def parse_llm_translations(content: str | None, originals: List[str]) -> List[str]:
    """Parse an LLM translation response safely without corrupting leading digits."""
    expected = len(originals)
    if expected == 0:
        return []
    raw = (content or "").strip()
    if not raw:
        return list(originals)

    fenced = _CODE_FENCE_RE.match(raw)
    if fenced:
        raw = fenced.group(1).strip()

    # 1. Preferred: exact JSON array of strings.
    if raw.startswith("["):
        try:
            parsed = json.loads(raw)
            if isinstance(parsed, list) and all(isinstance(item, (str, int, float)) for item in parsed):
                items = [str(item).strip() or originals[i] for i, item in enumerate(parsed[:expected])]
                while len(items) < expected:
                    items.append(originals[len(items)])
                return items
        except json.JSONDecodeError:
            pass

    # 2. Fallback: numbered lines ("1. 100 Days of Summer") mapped by explicit index.
    non_empty = [ln.strip() for ln in raw.splitlines() if ln.strip()]
    indexed: dict[int, str] = {}
    for ln in non_empty:
        match = _NUMBERED_LINE_RE.match(ln)
        if match:
            idx = int(match.group(1)) - 1
            if 0 <= idx < expected and idx not in indexed:
                text = match.group(2).strip()
                if text:
                    indexed[idx] = text
    if indexed:
        return [indexed.get(i, originals[i]) for i in range(expected)]

    # 3. Fallback: plain unnumbered lines in order.
    results = [ln for ln in non_empty[:expected]]
    while len(results) < expected:
        results.append(originals[len(results)])
    return results


class OpenRouterProvider(BaseProvider):
    def __init__(
        self,
        api_key: str,
        model: str,
        timeout: int = 30,
        client: httpx.Client | None = None,
    ):
        self.api_key = api_key
        self.model = model
        self.timeout = timeout
        self._owns_client = client is None
        self._client = client or httpx.Client(timeout=timeout)

    def _headers(self):
        return {
            "Authorization": f"Bearer {self.api_key}",
            "Content-Type": "application/json",
        }

    def translate(self, texts: List[str]) -> List[str]:
        if not texts:
            return []
        payload_text = json.dumps(texts, ensure_ascii=False)
        r = request_with_retry(
            lambda: self._client.post(
                f"{BASE_URL}/chat/completions",
                headers=self._headers(),
                json={
                    "model": self.model,
                    "messages": [
                        {"role": "system", "content": SYSTEM_PROMPT},
                        {"role": "user", "content": payload_text},
                    ],
                },
                timeout=self.timeout,
            )
        )
        choices = r.json().get("choices") or []
        content = choices[0].get("message", {}).get("content") if choices else None
        return parse_llm_translations(content, texts)

    def list_models(self) -> List[str]:
        r = request_with_retry(
            lambda: self._client.get(
                f"{BASE_URL}/models",
                headers=self._headers(),
                timeout=self.timeout,
            ),
            max_retries=1,
        )
        return sorted(m["id"] for m in r.json().get("data", []))

    def test_connection(self) -> dict:
        try:
            auth_resp = request_with_retry(
                lambda: self._client.get(
                    f"{BASE_URL}/auth/key",
                    headers=self._headers(),
                    timeout=self.timeout,
                ),
                max_retries=1,
            )
            auth_data = auth_resp.json().get("data", {}) if isinstance(auth_resp.json(), dict) else {}
            quota = None
            limit_rem = auth_data.get("limit_remaining")
            if isinstance(limit_rem, (int, float)):
                quota = f"${limit_rem:,.2f} remaining"
            models = self.list_models()
            return {
                "ok": True,
                "message": f"Connected — {len(models)} models available",
                "quota": quota,
            }
        except httpx.HTTPStatusError as e:
            return {"ok": False, "message": f"HTTP {e.response.status_code}", "quota": None}
        except Exception as e:
            return {"ok": False, "message": str(e), "quota": None}

    def close(self) -> None:
        if self._owns_client and self._client is not None:
            self._client.close()
