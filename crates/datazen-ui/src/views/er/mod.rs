//! Relation diagram metadata, prediction, layout and rendering helpers.

pub mod build_er_graph;
mod diagram;
pub mod edge_labels;
mod frame_timing;
mod view;
pub use view::er_view;
pub mod er_relation_legend;
pub(crate) mod metadata;
pub(crate) mod mounted_layered;
pub(crate) mod mounted_prediction;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod native_export;
pub mod node_metrics;
pub(crate) mod open_table;
pub mod relation_style;
pub mod table_node;
