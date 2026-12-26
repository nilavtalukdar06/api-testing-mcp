use std::collections::VecDeque;
use std::sync::Mutex;

use super::prepare::{PreparedRequest, RequestOptions, prepare_request};
use super::records::{describe_execution, record_execution};
use super::send::{Outcome, TIMEOUT, send_request};
use crate::db;
use crate::error::{Error, Result};
use crate::schemas::{BatchItem, ExecutionResult, RequestSpec};

const BODY_LIMIT: usize = 20_000;
const BATCH_BODY_LIMIT: usize = 2_000;
const MAX_PARALLEL: usize = 10;

fn record(
    prepared: &PreparedRequest,
    outcome: &Outcome,
    body_limit: usize,
) -> Result<ExecutionResult> {
    db::write(|db| {
        let execution = record_execution(db, prepared, outcome)?;
        Ok(describe_execution(db, execution, Some(body_limit))?.result)
    })
}

pub fn run_request(spec: &RequestSpec) -> Result<ExecutionResult> {
    let mut prepared = db::read(|db| prepare_request(db, spec, RequestOptions::default()))?;
    let outcome = send_request(&mut prepared, TIMEOUT);
    record(&prepared, &outcome, BODY_LIMIT)
}

pub fn run_batch(specs: &[RequestSpec]) -> Result<Vec<BatchItem>> {
    let prepared = db::read(|db| {
        let mut prepared = Vec::new();
        for spec in specs {
            prepared.push(match prepare_request(db, spec, RequestOptions::default()) {
                Ok(request) => Ok(request),
                Err(Error::Tool(message)) => Err(message),
                Err(error) => return Err(error),
            });
        }
        Ok(prepared)
    })?;

    let mut items = Vec::new();
    let mut waiting = VecDeque::new();
    for (index, prepared) in prepared.into_iter().enumerate() {
        match prepared {
            Ok(request) => {
                items.push(BatchItem {
                    index,
                    result: None,
                    error: None,
                });
                waiting.push_back((index, request));
            }
            Err(message) => items.push(BatchItem {
                index,
                result: None,
                error: Some(message),
            }),
        }
    }

    let waiting = Mutex::new(waiting);
    let next = || {
        waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
    };
    let work = || {
        let mut sent = Vec::new();
        while let Some((index, mut request)) = next() {
            let outcome = send_request(&mut request, TIMEOUT);
            sent.push((index, request, outcome));
        }
        sent
    };
    let mut sent: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..MAX_PARALLEL.min(specs.len()))
            .map(|_| scope.spawn(work))
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_default())
            .collect()
    });

    sent.sort_by_key(|(index, ..)| *index);
    for (index, request, outcome) in sent {
        items[index].result = Some(record(&request, &outcome, BATCH_BODY_LIMIT)?);
    }
    Ok(items)
}
