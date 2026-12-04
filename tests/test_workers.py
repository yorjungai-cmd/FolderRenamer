from workers.scan_worker import scan_paths
from workers.translation_worker import TranslationJob, build_batches, process_jobs


def test_scan_paths_non_recursive_skips_matching_subdirs(tmp_path):
    (tmp_path / "video.mp4").write_text("x")
    (tmp_path / "fake.mp4").mkdir()
    sub = tmp_path / "nested"
    sub.mkdir()
    (sub / "deep.mp4").write_text("y")

    found = []
    count = scan_paths([str(tmp_path)], {".mp4"}, False, found.append, lambda: False)

    assert count == 1
    assert found == [str(tmp_path / "video.mp4")]


def test_scan_paths_respects_cancel_flag(tmp_path):
    for i in range(5):
        (tmp_path / f"f{i}.mp4").write_text("x")

    found = []

    def on_file(path):
        found.append(path)

    count = scan_paths([str(tmp_path)], {".mp4"}, True, on_file, lambda: len(found) >= 2)
    assert count == 2
    assert len(found) == 2


def test_build_batches_enforces_max_texts_per_batch():
    jobs = [
        TranslationJob(file_id=f"f{i}.mp4", japanese_segments=["あ", "い", "う"], segment_indices=[0, 2, 4])
        for i in range(30)
    ]
    batches = build_batches(jobs, batch_size=50, max_texts_per_batch=50)

    assert len(batches) == 2
    assert all(sum(len(j.japanese_segments) for j in b) <= 50 for b in batches)
    assert sum(len(b) for b in batches) == 30


def test_process_jobs_emits_status_before_result_and_supports_cancel():
    events = []

    class FakeProvider:
        def translate(self, texts):
            return [f"EN:{t}" for t in texts]

    jobs = [
        TranslationJob(file_id="a.mp4", japanese_segments=["テスト"], segment_indices=[0]),
        TranslationJob(file_id="b.mp4", japanese_segments=["二番"], segment_indices=[0]),
    ]

    process_jobs(
        jobs,
        FakeProvider(),
        batch_size=1,
        delay_ms=0,
        on_status=lambda fid, st: events.append(("status", fid, st)),
        on_result=lambda fid, idx, tr: events.append(("result", fid, tr)),
        on_error=lambda fid, err: events.append(("error", fid, err)),
        on_progress=lambda d, t: None,
        on_eta=lambda s: None,
        cancel_flag=lambda: any(e[0] == "result" and e[1] == "a.mp4" for e in events),
        max_texts_per_batch=50,
    )

    assert ("status", "a.mp4", "done") in events
    assert ("result", "a.mp4", ["EN:テスト"]) in events
    assert events.index(("status", "a.mp4", "done")) < events.index(("result", "a.mp4", ["EN:テスト"]))
    assert not any(e[1] == "b.mp4" for e in events)
