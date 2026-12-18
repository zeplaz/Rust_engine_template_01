//! Logistics work area and its route overlay.

#[path = "logistics_orders_panel.rs"]
pub mod logistics_orders_panel;
#[path = "logistics_orders_overlay.rs"]
pub mod logistics_orders_overlay;
pub use logistics_orders_panel::{LogisticsOrdersPanelPlugin, LogisticsOrdersPanelState};
pub use logistics_orders_overlay::{build_orders_overlay, OrdersOverlayFrame, RouteTone};
