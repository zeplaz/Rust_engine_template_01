//! Pure decisions behind the Logistics drawer: what to tell the player about a blocked order,
//! which control keeps keyboard focus after a rebuild, and how far the detail area scrolls.

use bevy::ui::ComputedNode;

use super::PanelAction;
use crate::economy::logistics::orders::{
    FailReason, LogisticsOrdersSnapshot, OrderRow, OrderStatus, Priority, WaitReason,
};

/// `Do: <what the player can press or build> · Why: <cause>` for an order that is held up.
#[must_use]
pub fn blocked_advice(row: &OrderRow) -> Option<String> {
    let (source, sink, cargo) = (&row.source_name, &row.sink_name, &row.cargo);
    let (action, cause) = match row.status {
        OrderStatus::Waiting(reason) => match reason {
            WaitReason::NoVehicles => (
                "Raise this order's priority, cancel another to free trucks, or build the truck yard your first trucks wait for".to_string(),
                "all your compatible vehicles are busy, kept back for urgent orders, or have not arrived yet".to_string(),
            ),
            WaitReason::NoCompatibleVehicle => (
                "Cancel this order and send a cargo your fleet can carry".to_string(),
                format!("no vehicle you own can carry {cargo}"),
            ),
            WaitReason::SourceEmpty => (
                format!("Restock {source} or reorder from another source"),
                format!("{source} has no unreserved {cargo}"),
            ),
            WaitReason::Unreachable => (
                format!("Build or reopen the road from {source} to {sink}, bridges included"),
                format!("no road or open ground lets a truck reach {sink} from {source}"),
            ),
            WaitReason::NoDemand => (
                "Cancel this line and create it again under New order".to_string(),
                format!("{sink} asks for no {cargo}"),
            ),
            WaitReason::VehicleCap => (
                "Wait, or cancel and reorder with a higher truck cap".to_string(),
                "every truck allowed by the cap is out".to_string(),
            ),
            WaitReason::HostileSite => (
                "Cancel this order, or restore relations with the holder".to_string(),
                format!("{source} or {sink} is held by a hostile faction"),
            ),
            // Batching is normal running, not a blockage.
            WaitReason::FillingLoad => return None,
        },
        OrderStatus::Paused => (
            "Press Resume".to_string(),
            "this order is paused".to_string(),
        ),
        OrderStatus::Failed(FailReason::SiteRemoved) => (
            "Create a new order between existing sites".to_string(),
            "its source or destination was removed".to_string(),
        ),
        _ => return None,
    };
    Some(format!("Do: {action} · Why: {cause}"))
}

/// Advice for the first held-up live line feeding `(sink, cargo)`, unless another line is running.
#[must_use]
pub fn line_advice_for_demand(
    snap: &LogisticsOrdersSnapshot,
    sink: crate::economy::logistics::orders::SiteId,
    cargo: &str,
) -> Option<String> {
    let lines = || {
        snap.orders.iter().filter(move |o| {
            o.standing && o.sink == sink && o.cargo == cargo && !o.status.is_terminal()
        })
    };
    if lines().any(|o| o.status == OrderStatus::Active) {
        return None;
    }
    lines().find_map(blocked_advice)
}

/// Which control this is, ignoring values that change when it is pressed.
fn control_identity(action: &PanelAction) -> PanelAction {
    match action {
        PanelAction::SetOrderPriority(id, _) => PanelAction::SetOrderPriority(*id, Priority::Low),
        PanelAction::SitePriority(site, _) => PanelAction::SitePriority(*site, 0),
        PanelAction::Resume(id) => PanelAction::Pause(*id),
        other => other.clone(),
    }
}

/// A control's place among its siblings: identity plus its position within that identity.
pub type FocusSlot = (PanelAction, usize);

/// Slot of `controls[index]`, with `controls` in on-screen order.
#[must_use]
pub fn focus_slot(controls: &[PanelAction], index: usize) -> Option<FocusSlot> {
    let identity = control_identity(controls.get(index)?);
    let ordinal = controls[..index]
        .iter()
        .filter(|a| control_identity(a) == identity)
        .count();
    Some((identity, ordinal))
}

/// Index of the control that takes over `slot` after a rebuild; `Close` when it is gone.
#[must_use]
pub fn focus_successor(controls: &[PanelAction], slot: &FocusSlot) -> Option<usize> {
    let same: Vec<usize> = (0..controls.len())
        .filter(|&i| control_identity(&controls[i]) == slot.0)
        .collect();
    same.get(slot.1)
        .or_else(|| same.last())
        .copied()
        .or_else(|| controls.iter().position(|a| *a == PanelAction::Close))
}

/// New scroll offset after a wheel step, held inside `0..=max`.
#[must_use]
pub fn scrolled(current: f32, wheel_dy: f32, max: f32) -> f32 {
    (current.min(max) - wheel_dy).clamp(0.0, max.max(0.0))
}

/// Furthest logical scroll of a laid-out node; unlimited before its first layout.
#[must_use]
pub fn max_scroll_y(node: &ComputedNode) -> f32 {
    if node.size.y <= 0.0 {
        return f32::MAX;
    }
    ((node.content_size.y - node.size.y + node.scrollbar_size.y) * node.inverse_scale_factor)
        .max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::{OrderId, SiteId};

    fn row(status: OrderStatus) -> OrderRow {
        OrderRow {
            id: OrderId(1),
            owner: crate::economy::logistics::orders::OwnerId::PLAYER,
            standing: true,
            source: SiteId(1),
            sink: SiteId(2),
            source_name: "Depot".into(),
            sink_name: "Front".into(),
            cargo: "ammo".into(),
            unit: "t",
            priority: Priority::Normal,
            status,
            status_label: status.label(),
            quantity: None,
            delivered: 0,
            in_flight: 0,
            remaining: 0,
            trips_done: 0,
            trips_planned: 0,
            vehicles: 0,
            vehicle_cap: None,
            next_eta_ticks: None,
            fill_ratio: None,
            throughput_per_min: 0.0,
            lost: 0,
            created_tick: 0,
            finished_tick: None,
        }
    }

    #[test]
    fn blocked_orders_lead_with_action_then_cause() {
        assert_eq!(
            blocked_advice(&row(OrderStatus::Waiting(WaitReason::SourceEmpty))).as_deref(),
            Some("Do: Restock Depot or reorder from another source · Why: Depot has no unreserved ammo")
        );
        let cut = blocked_advice(&row(OrderStatus::Waiting(WaitReason::Unreachable))).unwrap();
        assert!(cut.starts_with("Do: Build or reopen the road from Depot to Front"), "{cut}");
        assert!(!cut.contains("busy"));
        assert!(blocked_advice(&row(OrderStatus::Paused))
            .unwrap()
            .starts_with("Do: Press Resume"));
        assert!(blocked_advice(&row(OrderStatus::Active)).is_none());
        assert!(blocked_advice(&row(OrderStatus::Waiting(WaitReason::FillingLoad))).is_none());
    }

    #[test]
    fn focus_stays_on_the_pressed_stepper_when_its_value_changes() {
        let site = |p| PanelAction::SitePriority(SiteId(3), p);
        let before = [PanelAction::Close, site(7), site(9), site(4)];
        let after = [PanelAction::Close, site(8), site(10), site(4)];
        let slot = focus_slot(&before, 2).unwrap();
        assert_eq!(focus_successor(&after, &slot), Some(2));
        assert_eq!(focus_successor(&[PanelAction::Close], &slot), Some(0));
        let pause = focus_slot(&[PanelAction::Pause(OrderId(1))], 0).unwrap();
        assert_eq!(
            focus_successor(&[PanelAction::Resume(OrderId(1))], &pause),
            Some(0)
        );
    }

    #[test]
    fn scroll_cannot_run_past_the_content() {
        assert_eq!(scrolled(90.0, -50.0, 100.0), 100.0);
        assert_eq!(scrolled(10.0, 50.0, 100.0), 0.0);
        assert_eq!(scrolled(500.0, 28.0, 100.0), 72.0);
    }
}
