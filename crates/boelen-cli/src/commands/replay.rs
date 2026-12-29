use std::path::Path;

use anyhow::{Context, Result};
use boelen_rt::CrashSnapshot;

/// Replay a recorded `.boelen/crashes/<id>.bcrash` snapshot deterministically (`F4-03`).
pub fn replay_from_dir(project_dir: &Path, id: &str) -> Result<CrashSnapshot> {
    let crashes_dir = project_dir.join(".boelen").join("crashes");
    let snap = CrashSnapshot::load(&crashes_dir, id)
        .with_context(|| format!("failed to load crash snapshot `{id}`"))?;
    println!("Replaying epoch {} (crash `{}`):", snap.epoch_id, snap.id);
    println!("  Error: {}", snap.error);
    for (k, v) in &snap.fields {
        println!("  {k} = {v}");
    }
    Ok(snap)
}

pub fn run(id: &str) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let _ = replay_from_dir(&cwd, id)?;
    Ok(())
}
