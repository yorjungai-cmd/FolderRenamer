from abc import ABC, abstractmethod
import time
from typing import Callable, List, TypeVar

import httpx

T = TypeVar("T")
RETRYABLE_STATUS_CODES = {429, 500, 502, 503, 504}


def request_with_retry(
    fn: Callable[[], httpx.Response],
    *,
    max_retries: int = 2,
    base_delay_s: float = 0.5,
) -> httpx.Response:
    """Execute an httpx request callable with bounded backoff on transient 429/5xx/network errors."""
    last_exc: Exception | None = None
    for attempt in range(max_retries + 1):
        try:
            response = fn()
            if response.status_code in RETRYABLE_STATUS_CODES and attempt < max_retries:
                retry_after = response.headers.get("Retry-After") if hasattr(response, "headers") else None
                delay = _parse_retry_after(retry_after, base_delay_s * (2 ** attempt))
                time.sleep(delay)
                continue
            response.raise_for_status()
            return response
        except httpx.HTTPStatusError as exc:
            last_exc = exc
            code = exc.response.status_code if exc.response is not None else 0
            if code in RETRYABLE_STATUS_CODES and attempt < max_retries:
                retry_after = exc.response.headers.get("Retry-After") if exc.response is not None else None
                delay = _parse_retry_after(retry_after, base_delay_s * (2 ** attempt))
                time.sleep(delay)
                continue
            raise
        except (httpx.TimeoutException, httpx.NetworkError) as exc:
            last_exc = exc
            if attempt < max_retries:
                time.sleep(base_delay_s * (2 ** attempt))
                continue
            raise
    if last_exc is not None:
        raise last_exc
    raise RuntimeError("Request failed without a response")


def _parse_retry_after(header_value: str | None, default_delay: float) -> float:
    if not header_value:
        return min(default_delay, 10.0)
    try:
        return max(0.0, min(float(header_value.strip()), 10.0))
    except ValueError:
        return min(default_delay, 10.0)


class BaseProvider(ABC):
    @abstractmethod
    def translate(self, texts: List[str]) -> List[str]: ...

    @abstractmethod
    def test_connection(self) -> dict:
        """Returns {'ok': bool, 'message': str, 'quota': str | None}"""
        ...

    def close(self) -> None:
        pass
