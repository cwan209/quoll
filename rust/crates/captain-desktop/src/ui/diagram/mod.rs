//! Diagrams drawn from Mermaid blocks (plan page, Captain's chat). Flowcharts: `parse`
//! reads the text, `layout` places one level of boxes and lines, `compound` nests groups (all
//! platform-free, so Linux CI tests them); `view` draws them in a Markdown document. Sequence
//! diagrams have the same three parts: `sequence`, `sequence_layout`, `sequence_view`; so have
//! entity-relationship diagrams: `erd`, `erd_layout`, `erd_view`. `fit` shrinks any into a narrow
//! panel; `page` shows one on its own, to zoom and drag (`zoom` has the arithmetic) and to write
//! `notes` on, each on one of its `spots` (`annotate`).

#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod annotate;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod burn;
mod compound;
mod drawing;
pub use drawing::Drawing;
pub mod erd;
pub mod erd_layout;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod erd_view;
mod finish;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod fit;
pub mod layout;
pub mod redrawn;
pub use compound::layout;
pub mod notes;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod page;
pub mod parse;
pub mod regions;
pub mod sequence;
pub mod sequence_layout;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod sequence_view;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod view;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub use view::{OnOpen, Pick, clickable, with_diagrams, with_opening_diagrams};
pub mod spots;
pub mod zoom;
