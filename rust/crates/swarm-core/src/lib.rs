//! SWARM protocol core: catalog, envelopes, tours, rendering, runs and tour player.

pub mod catalog;
pub mod envelope;
pub mod player;
pub mod render;
pub mod run;
pub mod schema;
pub mod tour;
pub mod url;
pub mod validate;

pub use catalog::{Catalog, CatalogError, Task};
pub use envelope::{
    Artifact, ArtifactType, Change, Check, CheckResult, Envelope, Question, Status,
};
pub use player::{load_and_start_tour, start_tour_server, PlayerError, RunningTour};
pub use render::render_envelope;
pub use run::{discover_project, short_run_label, RunListEntry, RunRecord, RunStore};
pub use tour::{Expect, Tour, TourStep};
pub use validate::{
    load_valid_envelope, load_valid_tour, validate_envelope_document, validate_envelope_file,
    validate_tour_artifact_in_run, validate_tour_document, validate_tour_file,
};

/// Open a URL in the operating system's default browser.
pub fn open_in_browser(url: &str) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "windows") {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", "", url]);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("open");
        command.arg(url);
        command
    } else {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };
    command.spawn().map(|_| ())
}
