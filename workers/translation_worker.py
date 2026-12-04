import time
from dataclasses import dataclass
from typing import List
from PyQt6.QtCore import QThread, pyqtSignal


@dataclass
class TranslationJob:
    file_id: str
    japanese_segments: List[str]   # texts to send to API
    segment_indices: List[int]     # positions in the Segment list for reconstruction


def build_batches(
    jobs: List[TranslationJob],
    batch_size: int,
    max_texts_per_batch: int = 50,
) -> List[List[TranslationJob]]:
    """Group jobs respecting both max files per batch and max text segments per request."""
    max_files = max(batch_size, 1)
    max_texts = max(max_texts_per_batch, 1)
    batches: List[List[TranslationJob]] = []
    current: List[TranslationJob] = []
    current_texts = 0

    for job in jobs:
        seg_count = len(job.japanese_segments)
        if current and (
            len(current) >= max_files
            or current_texts + seg_count > max_texts
        ):
            batches.append(current)
            current = []
            current_texts = 0
        current.append(job)
        current_texts += seg_count

    if current:
        batches.append(current)
    return batches


def _interruptible_sleep(delay_ms: int, cancel_flag) -> None:
    if delay_ms <= 0:
        return
    deadline = time.monotonic() + (delay_ms / 1000.0)
    while not cancel_flag():
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        time.sleep(min(remaining, 0.05))


def process_jobs(
    jobs,
    provider,
    batch_size,
    delay_ms,
    on_status,
    on_result,
    on_error,
    on_progress,
    on_eta,
    cancel_flag,
    *,
    max_texts_per_batch: int = 50,
):
    """Pure processing loop — no Qt dependency, fully testable."""
    total = len(jobs)
    done = 0
    batch_times: List[float] = []
    batches = build_batches(jobs, batch_size, max_texts_per_batch=max_texts_per_batch)

    for batch_idx, batch in enumerate(batches):
        if cancel_flag():
            break

        for job in batch:
            on_status(job.file_id, "translating")

        # Flatten all texts in this batch
        all_texts, text_map = [], []
        for j, job in enumerate(batch):
            for k, text in enumerate(job.japanese_segments):
                all_texts.append(text)
                text_map.append((j, k))

        t0 = time.monotonic()
        try:
            translated = provider.translate(all_texts)
            job_results = {j: {} for j in range(len(batch))}
            for idx, (j, k) in enumerate(text_map):
                job_results[j][k] = translated[idx] if idx < len(translated) else all_texts[idx]

            for j, job in enumerate(batch):
                trans_texts = [
                    job_results[j].get(k, job.japanese_segments[k])
                    for k in range(len(job.japanese_segments))
                ]
                # Emit status before result so downstream validation errors in on_result win.
                on_status(job.file_id, "done")
                on_result(job.file_id, job.segment_indices, trans_texts)
                done += 1
                on_progress(done, total)
        except Exception as e:
            for job in batch:
                on_error(job.file_id, str(e))
                on_status(job.file_id, "error")
                done += 1
                on_progress(done, total)

        elapsed = time.monotonic() - t0
        batch_times.append(elapsed)
        if len(batch_times) > 10:
            batch_times.pop(0)

        if done < total and not cancel_flag():
            avg = sum(batch_times) / len(batch_times)
            remaining_batches = len(batches) - (batch_idx + 1)
            on_eta(avg * max(remaining_batches, 0))
            _interruptible_sleep(delay_ms, cancel_flag)


class TranslationWorker(QThread):
    file_status_changed = pyqtSignal(str, str)
    translation_result = pyqtSignal(str, list, list)
    translation_error = pyqtSignal(str, str)
    progress_updated = pyqtSignal(int, int)
    eta_updated = pyqtSignal(float)

    def __init__(
        self,
        provider,
        jobs: List[TranslationJob],
        batch_size: int = 50,
        delay_ms: int = 200,
        max_texts_per_batch: int = 50,
    ):
        super().__init__()
        self.provider = provider
        self.jobs = jobs
        self.batch_size = batch_size
        self.delay_ms = delay_ms
        self.max_texts_per_batch = max_texts_per_batch
        self._cancel = False

    def cancel(self):
        self._cancel = True

    def run(self):
        try:
            process_jobs(
                self.jobs,
                self.provider,
                self.batch_size,
                self.delay_ms,
                on_status=self.file_status_changed.emit,
                on_result=self.translation_result.emit,
                on_error=self.translation_error.emit,
                on_progress=self.progress_updated.emit,
                on_eta=self.eta_updated.emit,
                cancel_flag=lambda: self._cancel,
                max_texts_per_batch=self.max_texts_per_batch,
            )
        finally:
            close_fn = getattr(self.provider, "close", None)
            if callable(close_fn):
                close_fn()
