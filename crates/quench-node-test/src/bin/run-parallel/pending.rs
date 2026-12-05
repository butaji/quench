//! Parallel observation of the pending Node fixtures, checkpointed as each one finishes.
use quench_node_test::case_process::{CaseObservation, observe_parallel_case};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::checkpoint::write_checkpoint_record;
use super::outcome_of;

pub(super) fn observe_pending_fixtures(
    entries: &[PathBuf],
    pending_indices: &[usize],
    jobs: usize,
    timeout_secs: u64,
    exe: &PathBuf,
    observations: &mut [Option<Result<CaseObservation, String>>],
    checkpoint_writer: &mut Option<BufWriter<std::fs::File>>,
    inventory_hash: u64,
) -> Option<String> {
    let next_entry = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..jobs.min(pending_indices.len()).max(1) {
            let sender = sender.clone();
            let next_entry = &next_entry;
            scope.spawn(move || {
                observe_claimed_fixtures(
                    next_entry,
                    entries,
                    pending_indices,
                    exe,
                    timeout_secs,
                    &sender,
                )
            });
        }
        drop(sender);
        store_observations(
            receiver,
            entries,
            observations,
            checkpoint_writer,
            inventory_hash,
        )
    })
}

/// Reports, checkpoints and stores each finished observation; returns the first checkpoint write error.
fn store_observations(
    receiver: mpsc::Receiver<(usize, Result<CaseObservation, String>)>,
    entries: &[PathBuf],
    observations: &mut [Option<Result<CaseObservation, String>>],
    checkpoint_writer: &mut Option<BufWriter<std::fs::File>>,
    inventory_hash: u64,
) -> Option<String> {
    let mut checkpoint_error = None;
    for (index, observation) in receiver {
        let result = outcome_of(&observation);
        println!("{:?} {}", result, entries[index].display());
        if let Err(error) = checkpoint_observation(
            checkpoint_writer,
            inventory_hash,
            &entries[index],
            &observation,
        ) {
            checkpoint_error.get_or_insert_with(|| error.to_string());
        }
        observations[index] = Some(observation);
    }
    checkpoint_error
}

/// Claims pending fixtures in order until none remain, sending each observation with its index.
fn observe_claimed_fixtures(
    next_entry: &AtomicUsize,
    entries: &[PathBuf],
    pending_indices: &[usize],
    exe: &Path,
    timeout_secs: u64,
    sender: &mpsc::Sender<(usize, Result<CaseObservation, String>)>,
) {
    loop {
        let pending_index = next_entry.fetch_add(1, Ordering::Relaxed);
        let Some(&index) = pending_indices.get(pending_index) else {
            break;
        };
        let observation =
            observe_parallel_case(exe, &entries[index], Duration::from_secs(timeout_secs));
        if sender.send((index, observation)).is_err() {
            break;
        }
    }
}

/// Appends one finished observation to the checkpoint when a checkpoint is being written.
fn checkpoint_observation(
    writer: &mut Option<BufWriter<std::fs::File>>,
    inventory_hash: u64,
    fixture: &PathBuf,
    observation: &Result<CaseObservation, String>,
) -> std::io::Result<()> {
    match writer.as_mut() {
        Some(writer) => write_checkpoint_record(writer, inventory_hash, fixture, observation),
        None => Ok(()),
    }
}
