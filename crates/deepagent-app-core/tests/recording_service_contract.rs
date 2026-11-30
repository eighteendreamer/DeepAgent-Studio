//! Compile the production recording module as an independent contract target.
//! This isolates microphone/WAV lifecycle tests from unrelated app-core unit suites.
//! No audio device is opened: the recorder thread test finalizes a real fixture WAV.
mod dto {
    pub use deepagent_app_core::RecordingSessionDto;
}

#[path = "../src/recording_service.rs"]
mod recording_service;
