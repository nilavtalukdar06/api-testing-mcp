use std::collections::HashMap;
use std::fs::OpenOptions;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::params;

use super::plan::{PlannedCase, RunPlan};
use super::step::{record_skipped, run_step};
use crate::db;
use crate::error::{Error, Result};
use crate::models::{Id, RunStatus, Time};
use crate::services::execution::Variables;

const STOP_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub struct Target {
    pub execution_id: Id,
    pub api_id: Id,
    pub environment_id: Id,
}

#[derive(Default)]
struct Finished {
    done: Mutex<bool>,
    changed: Condvar,
}

impl Finished {
    fn set(&self) {
        *lock(&self.done) = true;
        self.changed.notify_all();
    }

    fn wait(&self, longest: Duration) {
        let done = lock(&self.done);
        let _ = self
            .changed
            .wait_timeout_while(done, longest, |done| !*done);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

static RUNS: Mutex<Option<HashMap<Id, Arc<Finished>>>> = Mutex::new(None);

pub fn cancel_abandoned_runs() -> Result<()> {
    let path = db::data_dir().join(".server.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    if file.try_lock().is_ok() {
        db::write(|db| {
            db.execute(
                "UPDATE test_executions SET status = 'cancelled', completed_at = ?
                 WHERE status IN ('pending', 'running')",
                [Time::now()],
            )?;
            Ok(())
        })?;
        if cfg!(windows) {
            file.unlock()?;
        }
    }
    file.lock_shared()?;
    std::mem::forget(file);
    Ok(())
}

fn begin(execution_id: Id) -> Result<bool> {
    db::write(|db| {
        let changed = db.execute(
            "UPDATE test_executions SET status = 'running', started_at = ?
             WHERE id = ? AND status = 'pending'",
            params![Time::now(), execution_id],
        )?;
        Ok(changed == 1)
    })
}

fn finish(execution_id: Id, status: RunStatus) -> Result<bool> {
    db::write(|db| {
        let changed = db.execute(
            "UPDATE test_executions SET status = ?, completed_at = ?
             WHERE id = ? AND status IN ('pending', 'running')",
            params![status, Time::now(), execution_id],
        )?;
        Ok(changed == 1)
    })
}

fn is_running(execution_id: Id) -> Result<bool> {
    db::read(|db| {
        let running = db::count(
            db,
            "SELECT count(*) FROM test_executions WHERE id = ? AND status = 'running'",
            [execution_id],
        )?;
        Ok(running == 1)
    })
}

fn count_case(execution_id: Id, passed: bool) -> Result<()> {
    let column = if passed {
        "passed_tests"
    } else {
        "failed_tests"
    };
    db::write(|db| {
        db.execute(
            &format!("UPDATE test_executions SET {column} = {column} + 1 WHERE id = ?"),
            [execution_id],
        )?;
        Ok(())
    })
}

#[derive(PartialEq)]
enum Progress {
    Passed,
    Failed,
    Stopped,
}

fn run_case(
    target: &Target,
    case: &PlannedCase,
    variables: &mut Variables,
    even_if_stopped: bool,
) -> Result<Progress> {
    let mut passed = true;
    for step in &case.steps {
        if !even_if_stopped && !is_running(target.execution_id)? {
            return Ok(Progress::Stopped);
        }
        if passed {
            passed = run_step(target, case.id, step, variables)?;
        } else {
            record_skipped(target, case.id, step)?;
        }
    }
    Ok(if passed {
        Progress::Passed
    } else {
        Progress::Failed
    })
}

#[derive(Default)]
struct Extracted {
    shared: Variables,
    others: Variables,
}

fn run_tests(target: &Target, plan: &RunPlan, extracted: &mut Extracted) -> Result<bool> {
    for case in &plan.setup {
        match run_case(target, case, &mut extracted.shared, false)? {
            Progress::Passed => {}
            progress => return Ok(progress == Progress::Stopped),
        }
    }
    for case in &plan.tests {
        let mut variables = extracted.shared.clone();
        let progress = run_case(target, case, &mut variables, false)?;
        extracted.others.extend(variables);
        if progress == Progress::Stopped {
            return Ok(true);
        }
        count_case(target.execution_id, progress == Progress::Passed)?;
    }
    Ok(true)
}

fn run(target: &Target, plan: &RunPlan) -> Result<bool> {
    let mut extracted = Extracted::default();
    let result = run_tests(target, plan, &mut extracted);
    let mut variables = extracted.others;
    variables.extend(extracted.shared);
    for case in &plan.cleanup {
        run_case(target, case, &mut variables.clone(), true)?;
    }
    result
}

fn execute(target: &Target, plan: &RunPlan) -> Result<()> {
    if begin(target.execution_id)? {
        let ran = run(target, plan)?;
        let status = if ran {
            RunStatus::Completed
        } else {
            RunStatus::Failed
        };
        finish(target.execution_id, status)?;
    }
    Ok(())
}

pub fn start(target: Target, plan: RunPlan, wait_seconds: f64) {
    let finished = Arc::new(Finished::default());
    lock(&RUNS)
        .get_or_insert_default()
        .insert(target.execution_id, finished.clone());

    let done = finished.clone();
    std::thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| execute(&target, &plan)));
        let result = result.unwrap_or_else(|_| Err(Error::Internal("it panicked".into())));
        if let Err(error) = result {
            eprintln!("Test execution {} broke off: {error}", target.execution_id);
            if let Err(error) = finish(target.execution_id, RunStatus::Failed) {
                eprintln!("Its status could not be saved: {error}");
            }
        }
        lock(&RUNS)
            .get_or_insert_default()
            .remove(&target.execution_id);
        done.set();
    });
    finished.wait(Duration::from_secs_f64(wait_seconds));
}

pub fn stop(execution_id: Id) -> Result<()> {
    if finish(execution_id, RunStatus::Cancelled)? {
        let run = lock(&RUNS)
            .get_or_insert_default()
            .get(&execution_id)
            .cloned();
        if let Some(run) = run {
            run.wait(STOP_WAIT);
        }
    }
    Ok(())
}
