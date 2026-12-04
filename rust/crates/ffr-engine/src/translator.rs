use std::collections::HashMap;
use std::time::{Duration, Instant};

use ffr_api::provider::TranslationProvider;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationJob {
    pub file_id: String,
    pub japanese_segments: Vec<String>,
    pub segment_indices: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TranslationEvent {
    Status {
        file_id: String,
        status: String,
    },
    Result {
        file_id: String,
        segment_indices: Vec<usize>,
        translated: Vec<String>,
    },
    Error {
        file_id: String,
        message: String,
    },
    Progress {
        done: usize,
        total: usize,
    },
    Eta {
        seconds: f64,
    },
}

pub fn build_batches(
    jobs: &[TranslationJob],
    batch_size: usize,
    max_texts_per_batch: usize,
) -> Vec<Vec<TranslationJob>> {
    let max_files = batch_size.max(1);
    let max_texts = max_texts_per_batch.max(1);
    let mut batches = Vec::new();
    let mut current: Vec<TranslationJob> = Vec::new();
    let mut current_texts = 0usize;

    for job in jobs {
        let seg_count = job.japanese_segments.len();
        if !current.is_empty()
            && (current.len() >= max_files || current_texts + seg_count > max_texts)
        {
            batches.push(std::mem::take(&mut current));
            current_texts = 0;
        }
        current.push(job.clone());
        current_texts += seg_count;
    }
    if !current.is_empty() {
        batches.push(current);
    }
    batches
}

async fn interruptible_sleep(delay_ms: u64, cancel: &CancellationToken) {
    if delay_ms == 0 || cancel.is_cancelled() {
        return;
    }
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
        _ = cancel.cancelled() => {}
    }
}

pub async fn process_jobs<F>(
    jobs: &[TranslationJob],
    provider: &dyn TranslationProvider,
    batch_size: usize,
    delay_ms: u64,
    max_texts_per_batch: usize,
    cancel: &CancellationToken,
    mut on_event: F,
) where
    F: FnMut(TranslationEvent),
{
    let total = jobs.len();
    let mut done = 0usize;
    let mut batch_times: Vec<f64> = Vec::new();
    let batches = build_batches(jobs, batch_size, max_texts_per_batch);

    for (batch_idx, batch) in batches.iter().enumerate() {
        if cancel.is_cancelled() {
            break;
        }

        for job in batch {
            on_event(TranslationEvent::Status {
                file_id: job.file_id.clone(),
                status: "translating".to_string(),
            });
        }

        let mut all_texts = Vec::new();
        let mut text_map: Vec<(usize, usize)> = Vec::new();
        for (j, job) in batch.iter().enumerate() {
            for (k, text) in job.japanese_segments.iter().enumerate() {
                all_texts.push(text.clone());
                text_map.push((j, k));
            }
        }

        let t0 = Instant::now();
        match provider.translate(&all_texts).await {
            Ok(translated) => {
                let mut job_results: HashMap<usize, HashMap<usize, String>> = HashMap::new();
                for (idx, (j, k)) in text_map.iter().enumerate() {
                    let val = translated
                        .get(idx)
                        .cloned()
                        .unwrap_or_else(|| all_texts[idx].clone());
                    job_results.entry(*j).or_default().insert(*k, val);
                }

                for (j, job) in batch.iter().enumerate() {
                    let trans_texts: Vec<String> = (0..job.japanese_segments.len())
                        .map(|k| {
                            job_results
                                .get(&j)
                                .and_then(|m| m.get(&k))
                                .cloned()
                                .unwrap_or_else(|| job.japanese_segments[k].clone())
                        })
                        .collect();
                    // Emit status before result so downstream validation errors win.
                    on_event(TranslationEvent::Status {
                        file_id: job.file_id.clone(),
                        status: "done".to_string(),
                    });
                    on_event(TranslationEvent::Result {
                        file_id: job.file_id.clone(),
                        segment_indices: job.segment_indices.clone(),
                        translated: trans_texts,
                    });
                    done += 1;
                    on_event(TranslationEvent::Progress { done, total });
                }
            }
            Err(e) => {
                let msg = e.to_string();
                for job in batch {
                    on_event(TranslationEvent::Error {
                        file_id: job.file_id.clone(),
                        message: msg.clone(),
                    });
                    on_event(TranslationEvent::Status {
                        file_id: job.file_id.clone(),
                        status: "error".to_string(),
                    });
                    done += 1;
                    on_event(TranslationEvent::Progress { done, total });
                }
            }
        }

        let elapsed = t0.elapsed().as_secs_f64();
        batch_times.push(elapsed);
        if batch_times.len() > 10 {
            batch_times.remove(0);
        }

        if done < total && !cancel.is_cancelled() {
            let avg = batch_times.iter().sum::<f64>() / batch_times.len() as f64;
            let remaining_batches = batches.len().saturating_sub(batch_idx + 1);
            on_event(TranslationEvent::Eta {
                seconds: avg * remaining_batches as f64,
            });
            interruptible_sleep(delay_ms, cancel).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use ffr_api::provider::{ApiError, ConnectionTestResult};

    struct FakeProvider;

    #[async_trait]
    impl TranslationProvider for FakeProvider {
        async fn translate(&self, texts: &[String]) -> Result<Vec<String>, ApiError> {
            Ok(texts.iter().map(|t| format!("EN:{t}")).collect())
        }

        async fn test_connection(&self) -> ConnectionTestResult {
            ConnectionTestResult {
                ok: true,
                message: "ok".into(),
                quota: None,
            }
        }
    }

    #[test]
    fn build_batches_enforces_max_texts_per_batch() {
        let jobs: Vec<TranslationJob> = (0..30)
            .map(|i| TranslationJob {
                file_id: format!("f{i}.mp4"),
                japanese_segments: vec!["あ".into(), "い".into(), "う".into()],
                segment_indices: vec![0, 2, 4],
            })
            .collect();
        let batches = build_batches(&jobs, 50, 50);
        assert_eq!(batches.len(), 2);
        assert!(batches
            .iter()
            .all(|b| b.iter().map(|j| j.japanese_segments.len()).sum::<usize>() <= 50));
        assert_eq!(batches.iter().map(|b| b.len()).sum::<usize>(), 30);
    }

    #[tokio::test]
    async fn process_jobs_emits_status_before_result_and_supports_cancel() {
        let jobs = vec![
            TranslationJob {
                file_id: "a.mp4".into(),
                japanese_segments: vec!["テスト".into()],
                segment_indices: vec![0],
            },
            TranslationJob {
                file_id: "b.mp4".into(),
                japanese_segments: vec!["二番".into()],
                segment_indices: vec![0],
            },
        ];
        let cancel = CancellationToken::new();
        let mut events = Vec::new();
        process_jobs(&jobs, &FakeProvider, 1, 0, 50, &cancel, |ev| {
            if let TranslationEvent::Result { ref file_id, .. } = ev {
                if file_id == "a.mp4" {
                    cancel.cancel();
                }
            }
            events.push(ev);
        })
        .await;

        let status_idx = events
            .iter()
            .position(|e| {
                matches!(e, TranslationEvent::Status { file_id, status } if file_id == "a.mp4" && status == "done")
            })
            .unwrap();
        let result_idx = events
            .iter()
            .position(|e| {
                matches!(e, TranslationEvent::Result { file_id, translated, .. } if file_id == "a.mp4" && translated == &vec!["EN:テスト".to_string()])
            })
            .unwrap();
        assert!(status_idx < result_idx);
        assert!(!events.iter().any(|e| match e {
            TranslationEvent::Status { file_id, .. }
            | TranslationEvent::Result { file_id, .. }
            | TranslationEvent::Error { file_id, .. } => file_id == "b.mp4",
            _ => false,
        }));
    }
}
