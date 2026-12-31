//! Opens the models with ONNX Runtime.

use std::{path::Path, sync::OnceLock};

use ort::{
    environment::Environment,
    session::{
        Session,
        builder::{AutoDevicePolicy, GraphOptimizationLevel},
    },
};

use crate::{Error, Result};

/// Opens a model that works on this many processor cores.
pub fn open(path: &Path, threads: usize) -> Result<Session> {
    static RUNTIME: OnceLock<Environment> = OnceLock::new();
    if !path.exists() {
        return Err(Error::File { path: path.to_owned(), source: std::io::ErrorKind::NotFound.into() });
    }
    let runtime = match RUNTIME.get() {
        Some(runtime) => runtime,
        None => {
            let runtime = ort::init().with_telemetry(false).build()?;
            RUNTIME.get_or_init(|| runtime)
        }
    };
    // always the processor: other chips round differently, and Apple's cannot run these models
    let builder = Session::builder(runtime)?
        .with_auto_device(AutoDevicePolicy::PreferCPU)?
        .with_optimization_level(GraphOptimizationLevel::All)?;
    // waiting threads sleep instead of keeping the processor busy
    Ok(builder
        .with_inter_threads(1)?
        .with_intra_threads(threads)?
        .with_intra_op_spinning(false)?
        .commit_from_file(path)?)
}
