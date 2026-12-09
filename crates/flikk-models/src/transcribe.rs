//! transcribe.cpp, which runs the speech models (voice activity and
//! transcription) from their ggml files: on the GPU when it was built for
//! one (the `metal` and `vulkan` features) and the machine has it, else on
//! the CPU. A voice activity model stays on the CPU, where it is exact.

use anyhow::{Result, anyhow};
use std::path::Path;
use std::sync::Once;
use transcribe_cpp::{DeviceType, Model};

/// Load `model`; `what` names it in errors ("voice activity model").
pub fn load(model: &Path, what: &str) -> Result<Model> {
    // Its chatter goes through `log` instead of stderr.
    static LOGGING: Once = Once::new();
    LOGGING.call_once(transcribe_cpp::init_logging);
    Model::load(model).map_err(|e| anyhow!("could not load {what} {}: {e}", model.display()))
}

/// Whether `model` runs on a GPU, where its work takes turns
/// (`flikk_os::gpu`): a build for one still loads on the CPU when the
/// machine has none.
pub fn on_gpu(model: &Model) -> bool {
    model
        .device()
        .is_ok_and(|device| matches!(device.device_type, DeviceType::Gpu | DeviceType::Igpu))
}
