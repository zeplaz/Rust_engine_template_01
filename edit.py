import sys
root = sys.argv[1] + "/src/"
def sub(path, old, new, count=1):
    p = root + path
    s = open(p, encoding="utf-8", newline="").read()
    crlf = "\r\n" in s
    if crlf:
        old, new = old.replace("\n", "\r\n"), new.replace("\n", "\r\n")
    assert s.count(old) == count, (path, old, s.count(old))
    open(p, "w", encoding="utf-8", newline="").write(s.replace(old, new))

Y = "gui/hud/yard_card_section.rs"
sub(Y, """//! still need. Presentation only.

use bevy::prelude::*;
""", """//! still need. A depot with a truck yard also gets a collapsible Machines section (MACH-CARD): buy,
//! send and call back construction machines. Presentation only.

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::ui_widgets::Activate;
""")
sub(Y, "use crate::economy::logistics::orders::model::{CargoKind, OwnerId, SiteId};\n",
 "use crate::economy::logistics::orders::model::{CargoKind, MachineKind, OwnerId, SiteId, VehicleId};\n")
sub(Y, "use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};\n",
 "use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, MachineRow, MachineState, MachineYardRow, SiteRole};\n")
sub(Y, "use crate::gui::logistics_focus::HudLogisticsFocus;\n", """use crate::gui::front_controls::{build_tool_blocks_front_orders, FrontMapCursor};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::logistics_orders_panel::{next_control, reveal_delta};
""")
sub(Y, "use crate::gui::style::widgets::{spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP};\n",
 """use crate::gui::style::widgets::{
    scroll_column_bundle, spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP,
};
""")

sub(Y, """/// The yard's trucks against its bays: `based` trucks belong here (parked or on the road) and
/// `waiting` have not arrived. The depot builds no truck once they fill the bays.
#[must_use]
pub fn yard_fleet_lines(based: usize, waiting: u32, capacity: usize) -> String {
    let claimed = based + waiting as usize;
    let mut text = format!("Trucks of this yard: {based}, bays: {capacity}");
""", """/// The yard's trucks against its bays: `based` trucks belong here (parked or on the road),
/// `waiting` have not arrived and each of the `machines` takes two bays. The depot builds no truck
/// once the bays are filled.
#[must_use]
pub fn yard_fleet_lines(based: usize, machines: usize, waiting: u32, capacity: usize) -> String {
    let claimed = based + waiting as usize + machines * 2;
    let mut text = format!("Trucks of this yard: {based}, bays: {capacity}");
    if machines > 0 {
        text += &format!("\\nMachines of this yard: {machines} (2 bays each)");
    }
""")
sub(Y, """                .map_or((0, 0), |o| (o.sim.trucks_based_at(yard), o.sim.trucks_waiting_at(yard)));
""", """                .map_or((0, 0), |o| (o.sim.trucks_based_at(yard), o.sim.trucks_waiting_at(yard)));
            let machines = snapshot.0.machine_yards.iter().find(|r| r.site == yard).map_or(0, |r| r.machines as usize);
""")
sub(Y, "&yard_fleet_lines(based, waiting, capacity)", "&yard_fleet_lines(based, machines, waiting, capacity)")

MACH = r'''// --- Machines section (MACH-CARD) ---

/// One button of the Machines section; also what keeps keyboard focus across a rebuild.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineControl {
    /// Opens or closes the section.
    Toggle,
    Buy(MachineKind),
    /// Starts (or drops) the pick of a tile for this machine.
    Send(VehicleId),
    CallBack(VehicleId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum MachineItem {
    Line(String),
    Button { control: MachineControl, label: String, enabled: bool, selected: bool },
}

/// What the section shows, kept on it.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct MachineView {
    site: SiteId,
    owner: OwnerId,
    header: String,
    /// Empty while the section is closed.
    items: Vec<MachineItem>,
}

impl MachineView {
    /// Same buttons in the same places: only the text lines need writing.
    fn same_controls(&self, other: &Self) -> bool {
        self.site == other.site
            && self.header == other.header
            && self.items.len() == other.items.len()
            && self.items.iter().zip(&other.items).all(|pair| match pair {
                (MachineItem::Line(_), MachineItem::Line(_)) => true,
                (a, b) => a == b,
            })
    }
}

/// Text line at this index of [`MachineView`].
#[derive(Component)]
pub struct MachineLineText(usize);

/// The scrolling body of the open section.
#[derive(Component)]
pub struct MachineList;

/// The machine waiting for the player to pick its tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MachinePick {
    site: SiteId,
    owner: OwnerId,
    vehicle: VehicleId,
}

/// Card state of the Machines section.
#[derive(Resource, Debug, Default)]
pub struct MachineCardUi {
    pub open: bool,
    pub picking: Option<MachinePick>,
}

/// What a machine is doing, in the player's words.
#[must_use]
pub fn machine_state_line(m: &MachineRow) -> String {
    let at = m.tile.map(|[x, y]| format!(" tile {x}, {y}"));
    let doing = match m.state {
        MachineState::InYard => "in the yard".to_owned(),
        MachineState::Outbound => format!("on its way to{}", at.unwrap_or_else(|| " its tile".to_owned())),
        MachineState::OnSite => format!("standing at{}", at.unwrap_or_else(|| " its tile".to_owned())),
        MachineState::Returning => "coming back to the yard".to_owned(),
    };
    let held = if m.held { ", stopped: damaged or no way through" } else { "" };
    format!("{} #{}: {doing}{held}", m.kind.label(), m.id.0)
}

/// The section for one depot yard.
#[must_use]
pub fn machine_view(snap: &LogisticsOrdersSnapshot, yard: &MachineYardRow, open: bool, picking: Option<VehicleId>) -> MachineView {
    let header = format!("{} machines ({})", if open { "Hide" } else { "Show" }, yard.machines);
    let mut items = Vec::new();
    if open {
        for offer in &yard.offers {
            items.push(MachineItem::Button {
                control: MachineControl::Buy(offer.kind),
                label: format!("Buy {}: {}", offer.kind.label(), bill_text(&offer.price)),
                enabled: offer.refusal.is_none(),
                selected: false,
            });
            if let Some(why) = &offer.refusal {
                items.push(MachineItem::Line(format!("Cannot buy: {}", why.label())));
            }
        }
        for m in snap.machines.iter().filter(|m| m.home == yard.site && m.owner == yard.owner) {
            let name = format!("{} #{}", m.kind.label(), m.id.0);
            let chosen = picking == Some(m.id);
            items.push(MachineItem::Line(machine_state_line(m)));
            items.push(MachineItem::Button {
                control: MachineControl::Send(m.id),
                label: if chosen { "Click a tile in the world (Esc cancels)".to_owned() } else { format!("Send {name}") },
                enabled: true,
                selected: chosen,
            });
            items.push(MachineItem::Button {
                control: MachineControl::CallBack(m.id),
                label: format!("Call back {name}"),
                enabled: matches!(m.state, MachineState::Outbound | MachineState::OnSite),
                selected: false,
            });
        }
    }
    MachineView { site: yard.site, owner: yard.owner, header, items }
}

/// A button of the section was activated (mouse, or Enter / Space while it has focus).
fn activate_machine_control(
    event: On<Activate>,
    buttons: Query<(&MachineControl, &UiButton)>,
    views: Query<&MachineView>,
    mut ui: ResMut<MachineCardUi>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let (Ok((control, button)), Some(view)) = (buttons.get(event.entity), views.iter().next()) else {
        return;
    };
    if button.disabled {
        return;
    }
    let (site, owner) = (view.site, view.owner);
    match *control {
        MachineControl::Toggle => {
            ui.open = !ui.open;
            ui.picking = None;
        }
        MachineControl::Buy(kind) => {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::BuyMachine { owner, home: site, kind }));
        }
        MachineControl::Send(vehicle) => {
            let same = ui.picking.is_some_and(|p| p.vehicle == vehicle);
            ui.picking = (!same).then_some(MachinePick { site, owner, vehicle });
        }
        MachineControl::CallBack(vehicle) => {
            ui.picking = None;
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::CallBackMachine { owner, vehicle }));
        }
    }
}

/// While a machine waits for its tile: a click on the map sends it, Esc drops the pick. The click
/// and the Esc are taken here, so nothing else on the map or the HUD acts on them.
#[allow(clippy::too_many_arguments)]
pub fn machine_send_pick_system(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    cursor: Option<Res<FrontMapCursor>>,
    tool: Option<Res<crate::construction::ActiveBuildTool>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    views: Query<&MachineView>,
    mut ui: ResMut<MachineCardUi>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let Some(pick) = ui.picking else { return };
    let still_shown = views.iter().any(|v| v.site == pick.site)
        && snapshot.is_some_and(|s| s.0.machines.iter().any(|m| m.id == pick.vehicle));
    if !still_shown || build_tool_blocks_front_orders(tool.as_deref()) {
        ui.picking = None;
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        ui.picking = None;
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let at = cursor.filter(|c| c.free).and_then(|c| c.xy).filter(|p| p.x >= 0.0 && p.y >= 0.0);
    let Some(at) = at else { return };
    mouse.reset(MouseButton::Left);
    let tile = [at.x.floor() as i32, at.y.floor() as i32];
    requests.write(LogisticsOrderRequest(LogisticsOrderCommand::SendMachine {
        owner: pick.owner,
        vehicle: pick.vehicle,
        tile,
    }));
    ui.picking = None;
}

/// Tab enters the section and, with Shift and the arrows, moves in it; Esc leaves it. Enter and
/// Space are pressed by the focused button itself; they and the arrows are kept from the map.
pub fn machine_card_keyboard_system(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    focus: Option<ResMut<InputFocus>>,
    sections: Query<Entity, With<MachineView>>,
    children: Query<&Children>,
    controls: Query<&UiButton, With<MachineControl>>,
    orders_window: Option<Res<crate::gui::LogisticsOrdersPanelState>>,
) {
    let (Some(mut focus), Some(root)) = (focus, sections.iter().next()) else { return };
    if orders_window.is_some_and(|w| w.visible) {
        return;
    }
    let (entities, enabled): (Vec<Entity>, Vec<bool>) = children
        .iter_descendants_depth_first::<Children>(root)
        .filter_map(|e| controls.get(e).ok().map(|b| (e, !b.disabled)))
        .unzip();
    let focused = focus.get();
    let current = entities.iter().position(|e| Some(*e) == focused);
    // Focus on some other widget keeps its keys.
    if current.is_none() && focused.is_some() {
        return;
    }
    if current.is_some() && keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        focus.clear();
        return;
    }
    let tab = keys.just_pressed(KeyCode::Tab);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let back = (tab && shift) || keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::ArrowLeft]);
    let forward = tab || keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::ArrowRight]);
    let target = if (current.is_some() && (back || forward)) || tab {
        next_control(&enabled, current, back)
    } else {
        None
    };
    if current.is_some() {
        for code in [
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
            KeyCode::Enter,
            KeyCode::NumpadEnter,
            KeyCode::Space,
        ] {
            keys.reset(code);
        }
    }
    if tab {
        keys.reset(KeyCode::Tab);
    }
    if let Some(i) = target {
        focus.set(entities[i], FocusCause::Navigated);
    }
}

/// Spawn / remove / refresh the Machines section inside the site card.
#[allow(clippy::too_many_arguments)]
pub fn sync_machine_section_system(
    mut commands: Commands,
    yard: (Res<HudLogisticsFocus>, YardFocusIds),
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    ui: Res<MachineCardUi>,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    mut sections: Query<(Entity, &mut MachineView)>,
    mut texts: Query<(&MachineLineText, &mut Text)>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let Some(snapshot) = snapshot else { return };
    let (focus, ids) = yard;
    let view = focus
        .tracked_entity
        .and_then(|e| ids.ids.get(e).ok())
        .and_then(|id| snapshot.0.machine_yards.iter().find(|r| r.site == id.0 && r.owner == OwnerId::PLAYER))
        .map(|row| machine_view(&snapshot.0, row, ui.open, ui.picking.map(|p| p.vehicle)));
    let mut kept = false;
    for (e, mut shown) in &mut sections {
        match &view {
            Some(view) if !kept && view.same_controls(&shown) => {
                kept = true;
                if *shown != *view {
                    *shown = view.clone();
                    for (line, mut text) in &mut texts {
                        if let Some(MachineItem::Line(now)) = view.items.get(line.0) {
                            if text.0 != *now {
                                text.0.clone_from(now);
                            }
                        }
                    }
                }
            }
            _ => commands.entity(e).despawn(),
        }
    }
    let (false, Some(view), Ok(card), (Some(palette), Some(mono))) = (kept, view, card.single(), style) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    let column = || Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(GAP),
        ..default()
    };
    let ring = || Outline::new(Val::Px(2.0), Val::Px(0.0), Color::NONE);
    commands.entity(card).with_children(|root| {
        root.spawn((view.clone(), column())).with_children(|sec| {
            spawn_button(sec, &kit, &view.header, UiButton::new(UiButtonVariant::Normal), (MachineControl::Toggle, ring()))
                .observe(activate_machine_control);
            if view.items.is_empty() {
                return;
            }
            // A long fleet scrolls instead of growing the card off the screen.
            let body = Node { max_height: Val::Vh(30.0), ..column() };
            sec.spawn((MachineList, scroll_column_bundle(body))).with_children(|list| {
                for (i, item) in view.items.iter().enumerate() {
                    match item {
                        MachineItem::Line(line) => {
                            list.spawn((
                                MachineLineText(i),
                                Text::new(line.clone()),
                                kit.text_font(FONT_SMALL),
                                TextColor(palette.bevy_primary_text()),
                            ));
                        }
                        MachineItem::Button { control, label, enabled, selected } => {
                            let state = UiButton::new(UiButtonVariant::Normal).disabled(!*enabled).selected(*selected);
                            spawn_button(list, &kit, label, state, (*control, ring())).observe(activate_machine_control);
                        }
                    }
                }
            });
        });
    });
}

/// Shows which button has the keyboard, scrolls it into view, and keeps focus and scroll when the
/// section is built again.
pub fn paint_machine_focus_system(
    palette: Res<crate::gui::style::UiPalette>,
    focus: Option<ResMut<InputFocus>>,
    mut controls: Query<(Entity, &MachineControl, &mut Outline, &ComputedNode, &UiGlobalTransform)>,
    parents: Query<&ChildOf>,
    mut lists: Query<(Ref<MachineList>, &ComputedNode, &UiGlobalTransform, &mut ScrollPosition)>,
    mut held: Local<Option<(Entity, MachineControl)>>,
    mut scrolled: Local<(f32, Option<Entity>)>,
) {
    for (marker, _, _, mut scroll) in &mut lists {
        if marker.is_added() {
            scroll.0.y = scrolled.0;
        } else {
            scrolled.0 = scroll.0.y;
        }
    }
    let Some(mut focus) = focus else { return };
    // The focused button was rebuilt or removed: take its successor.
    if let Some((old, key)) = *held {
        if !controls.contains(old) && focus.get().is_none_or(|f| f == old) {
            match controls.iter().find(|(_, c, ..)| **c == key) {
                Some((e, ..)) => focus.set(e, FocusCause::Navigated),
                None => focus.clear(),
            }
        }
    }
    let focused = focus.get();
    *held = focused.and_then(|f| controls.get(f).ok().map(|(e, c, ..)| (e, *c)));
    for (e, _, mut outline, ..) in &mut controls {
        let color = if focused == Some(e) { palette.bevy_accent_hot() } else { Color::NONE };
        if outline.color != color {
            outline.color = color;
        }
    }
    let Some(target) = focused.filter(|f| scrolled.1 != Some(*f)) else { return };
    let Ok((_, _, _, node, at)) = controls.get(target) else { return };
    if node.size.y <= 0.0 {
        return; // not laid out yet
    }
    scrolled.1 = Some(target);
    for ancestor in parents.iter_ancestors(target) {
        let Ok((_, view, view_at, mut scroll)) = lists.get_mut(ancestor) else { continue };
        let logical = view.inverse_scale_factor;
        let delta = reveal_delta(
            (view_at.translation.y - view.size.y * 0.5) * logical,
            view.size.y * logical,
            (at.translation.y - node.size.y * 0.5) * logical,
            node.size.y * logical,
        );
        if delta != 0.0 {
            scroll.0.y = (scroll.0.y + delta).max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
'''
sub(Y, "#[cfg(test)]\nmod tests {\n", MACH)

sub(Y, "        let full = yard_fleet_lines(63, 0, 26);", "        let full = yard_fleet_lines(63, 0, 0, 26);")
sub(Y, "yard_fleet_lines(20, 6, 26);", "yard_fleet_lines(20, 0, 6, 26);")
sub(Y, "        let room = yard_fleet_lines(20, 0, 26);", "        let room = yard_fleet_lines(20, 0, 0, 26);")

TESTS = r'''    const DEPOT: SiteId = SiteId(1);
    const TRUCK: VehicleId = VehicleId(4);

    fn machine(state: MachineState) -> MachineRow {
        MachineRow {
            id: TRUCK,
            owner: OwnerId::PLAYER,
            kind: MachineKind::Dozer,
            home: DEPOT,
            state,
            tile: Some([3, 5]),
            confirmed_pose_m: None,
            held: false,
        }
    }

    fn yard_row(refusal: Option<crate::economy::logistics::orders::sim::machines::MachineRefusal>) -> MachineYardRow {
        use crate::economy::logistics::orders::snapshot::MachineOffer;
        MachineYardRow {
            site: DEPOT,
            owner: OwnerId::PLAYER,
            machines: 1,
            offers: vec![MachineOffer { kind: MachineKind::Loader, price: vec![("Steel".into(), 9)], refusal }],
        }
    }

    fn card_world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Messages<LogisticsOrderRequest>>();
        world.init_resource::<MachineCardUi>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        let snap = LogisticsOrdersSnapshot { machines: vec![machine(MachineState::OnSite)], ..Default::default() };
        let view = world.spawn(machine_view(&snap, &yard_row(None), true, None)).id();
        world.insert_resource(LogisticsOrdersSnapshotRes(snap));
        (world, view)
    }

    fn press(world: &mut World, control: MachineControl) {
        let entity = world
            .spawn((control, UiButton::new(UiButtonVariant::Normal)))
            .observe(activate_machine_control)
            .id();
        world.trigger(Activate { entity });
        world.flush();
    }

    fn sent(world: &mut World) -> Vec<LogisticsOrderCommand> {
        world.resource_mut::<Messages<LogisticsOrderRequest>>().drain().map(|r| r.0).collect()
    }

    #[test]
    fn a_kind_that_cannot_be_bought_is_disabled_and_says_why() {
        use crate::economy::logistics::orders::sim::machines::MachineRefusal;
        let snap = LogisticsOrdersSnapshot::default();
        let view = machine_view(&snap, &yard_row(Some(MachineRefusal::YardFull)), true, None);
        assert!(matches!(&view.items[0], MachineItem::Button { enabled: false, .. }), "{view:?}");
        assert_eq!(view.items[1], MachineItem::Line("Cannot buy: the yard has no two free bays".into()));
        let closed = machine_view(&snap, &yard_row(None), false, None);
        assert!(closed.items.is_empty());
    }

    #[test]
    fn buy_and_call_back_send_one_request_each() {
        let (mut world, _) = card_world();
        press(&mut world, MachineControl::Buy(MachineKind::Loader));
        let got = sent(&mut world);
        assert_eq!(got, vec![LogisticsOrderCommand::BuyMachine { owner: OwnerId::PLAYER, home: DEPOT, kind: MachineKind::Loader }]);
        press(&mut world, MachineControl::CallBack(TRUCK));
        let got = sent(&mut world);
        assert_eq!(got, vec![LogisticsOrderCommand::CallBackMachine { owner: OwnerId::PLAYER, vehicle: TRUCK }]);
    }

    #[test]
    fn send_waits_for_a_click_on_the_map_and_takes_it() {
        use bevy::ecs::system::RunSystemOnce;
        let (mut world, _) = card_world();
        press(&mut world, MachineControl::Send(TRUCK));
        assert!(sent(&mut world).is_empty());
        world.insert_resource(FrontMapCursor { xy: Some(Vec2::new(7.6, 2.1)), free: true, px_per_tile: 1.0 });
        world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        world.run_system_once(machine_send_pick_system).expect("pick");
        let got = sent(&mut world);
        assert_eq!(got, vec![LogisticsOrderCommand::SendMachine { owner: OwnerId::PLAYER, vehicle: TRUCK, tile: [7, 2] }]);
        assert!(!world.resource::<ButtonInput<MouseButton>>().just_pressed(MouseButton::Left));
        assert!(world.resource::<MachineCardUi>().picking.is_none());
    }

    #[test]
    fn esc_drops_the_pick_and_reaches_nothing_else() {
        use bevy::ecs::system::RunSystemOnce;
        let (mut world, _) = card_world();
        press(&mut world, MachineControl::Send(TRUCK));
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        world.run_system_once(machine_send_pick_system).expect("pick");
        assert!(world.resource::<MachineCardUi>().picking.is_none());
        assert!(!world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Escape));
        assert!(sent(&mut world).is_empty());
    }

    #[test]
    fn a_machine_takes_two_bays_on_the_card() {
        let text = yard_fleet_lines(3, 2, 1, 10);
        assert!(text.contains("Machines of this yard: 2") && text.contains("Bays free for more trucks: 2"), "{text}");
        assert!(yard_fleet_lines(4, 3, 0, 10).contains("No bay is free"));
    }

    #[test]
    fn each_machine_state_reads_plainly() {
        let line = |state| machine_state_line(&machine(state));
        assert_eq!(line(MachineState::InYard), "Bulldozer #4: in the yard");
        assert_eq!(line(MachineState::Outbound), "Bulldozer #4: on its way to tile 3, 5");
        assert_eq!(line(MachineState::OnSite), "Bulldozer #4: standing at tile 3, 5");
        assert_eq!(line(MachineState::Returning), "Bulldozer #4: coming back to the yard");
        let held = MachineRow { held: true, ..machine(MachineState::Outbound) };
        assert!(machine_state_line(&held).ends_with("stopped: damaged or no way through"));
    }

    #[test]
    fn yard_section_systems_have_disjoint_queries() {
'''
sub(Y, """    #[test]
    fn yard_section_systems_have_disjoint_queries() {
""", TESTS)
sub(Y, "        init_ok(ask_yard_extensions_system);\n", """        init_ok(ask_yard_extensions_system);
        init_ok(sync_machine_section_system);
        init_ok(machine_send_pick_system);
        init_ok(machine_card_keyboard_system);
        init_ok(paint_machine_focus_system);
""")

L = "gui/logistics_orders_panel.rs"
sub(L, "\nfn next_control(", "\npub(crate) fn next_control(")
sub(L, "\nfn reveal_delta(", "\npub(crate) fn reveal_delta(")

H = "gui/in_game_hud.rs"
sub(H, """            .init_resource::<crate::gui::hud::plant_info_card::HudSiteShortage>()
""", """            .init_resource::<crate::gui::hud::plant_info_card::HudSiteShortage>()
            // MACH-CARD: the yard card's Machines section.
            .init_resource::<crate::gui::hud::yard_card_section::MachineCardUi>()
            .add_systems(
                // Before `Update`, so the map never sees a click or key the section has taken.
                PreUpdate,
                (
                    crate::gui::hud::yard_card_section::machine_send_pick_system,
                    crate::gui::hud::yard_card_section::machine_card_keyboard_system,
                )
                    .chain()
                    .after(bevy::input::InputSystems)
                    .after(crate::gui::hud::sim_build_picker_panel::sim_library_keyboard)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (
                    crate::gui::hud::yard_card_section::sync_machine_section_system
                        .after(crate::gui::hud::yard_card_section::sync_yard_card_section_system),
                    crate::gui::hud::yard_card_section::paint_machine_focus_system,
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            )
""")

V = "gui/hud/vehicle_info_card.rs"
sub(V, "use crate::economy::logistics::orders::model::{Vehicle, VehiclePhase};\n",
 "use crate::economy::logistics::orders::model::{Vehicle, VehicleMode, VehiclePhase};\n")
sub(V, """        VehiclePhase::Unloading(_) => "unloading".to_string(),
        VehiclePhase::Returning(l) =>""", """        VehiclePhase::Unloading(_) => "unloading".to_string(),
        VehiclePhase::Returning(l) if matches!(v.mode, VehicleMode::Machine { job: Some(_), .. }) => {
            format!("driving to the tile it was sent to ({:.0} %)", l.fraction() * 100.0)
        }
        VehiclePhase::Returning(l) if v.mode.is_machine() => format!("driving back to its yard ({:.0} %)", l.fraction() * 100.0),
        VehiclePhase::Returning(l) =>""")
sub(V, """        VehiclePhase::Idle => "idle".to_string(),
""", """        VehiclePhase::Idle if matches!(v.mode, VehicleMode::Machine { job: Some(stop), .. } if stop == v.at) => {
            "standing at the tile it was sent to".to_string()
        }
        VehiclePhase::Idle => "idle".to_string(),
""")
sub(V, """        None => lines.push(format!("Cargo:     empty (capacity {})", v.capacity_units)),
""", """        None if v.mode.is_machine() => {}
        None => lines.push(format!("Cargo:     empty (capacity {})", v.capacity_units)),
""")
sub(V, "    lines.extend(idle_line(sim.as_ref().and_then(|s| s.sim.idle_reason(v.id))));\n",
 """    // Orders are for trucks; a machine waits for none.
    if !v.mode.is_machine() {
        lines.extend(idle_line(sim.as_ref().and_then(|s| s.sim.idle_reason(v.id))));
    }
""")
sub(V, """    #[test]
    fn the_card_says_what_the_truck_carries_and_where() {""", """    #[test]
    fn a_machine_on_its_way_out_is_not_driving_home() {
        use crate::economy::logistics::orders::model::MachineKind;
        let mut v = Vehicle {
            id: VehicleId(4),
            owner: OwnerId::PLAYER,
            class_mask: CargoClassMask(0),
            capacity_units: 0,
            speed_mps: 4.0,
            home: SiteId(1),
            at: SiteId(1),
            phase: VehiclePhase::Returning(Leg::new(10)),
            assignment: None,
            mode: VehicleMode::Machine { kind: MachineKind::Dozer, job: Some(SiteId(9)) },
            signal_hold: false,
            no_route_retries: 0,
            road_trip: None,
            stands_m: None,
            unknown_legacy_held: false,
            turned_back: None,
        };
        let name = |_: u32| "HQ".to_string();
        let out = vehicle_card_lines(&v, &name, 1, None).join("\\n");
        assert!(out.contains("BULLDOZER #4") && out.contains("to the tile it was sent to"), "{out}");
        assert!(!out.contains("driving home") && !out.contains("Cargo:"), "{out}");
        v.mode = VehicleMode::Machine { kind: MachineKind::Dozer, job: None };
        let back = vehicle_card_lines(&v, &name, 1, None).join("\\n");
        assert!(back.contains("driving back to its yard"), "{back}");
    }

    #[test]
    fn the_card_says_what_the_truck_carries_and_where() {""")

M = "economy/logistics/orders/sim.rs"
sub(M, """    #[serde(skip)]
    pub cargo_lost_to_flood: u64,
""", """    #[serde(skip)]
    pub cargo_lost_to_flood: u64,
    /// The machines among them, in the order they were lost. Not persisted.
    #[serde(skip)]
    pub machines_lost_to_flood: Vec<MachineKind>,
""")
sub(M, """        for vid in lost {
            if let Some(cargo) = self.remove_destroyed_vehicle(vid) {
                self.cargo_lost_to_flood""", """        for vid in lost {
            let machine = self.vehicles.get(&vid).and_then(|v| match v.mode {
                VehicleMode::Machine { kind, .. } => Some(kind),
                _ => None,
            });
            if let Some(cargo) = self.remove_destroyed_vehicle(vid) {
                self.machines_lost_to_flood.extend(machine);
                self.cargo_lost_to_flood""")

F = "economy/logistics/orders/vehicle_flood.rs"
sub(F, """    mut told: Local<Option<u64>>,
) {""", """    mut told: Local<Option<u64>>,
    mut told_machines: Local<usize>,
) {""")
sub(F, """    if new == 0 {
        return;
    }
    push_player_event_row(""", """    let machines = &sim.sim.machines_lost_to_flood;
    let from = std::mem::replace(&mut *told_machines, machines.len()).min(machines.len());
    if new == 0 {
        return;
    }
    push_player_event_row(""")
sub(F, """            label: format!("Flood took {new} truck{}", if new == 1 { "" } else { "s" }),
""", """            label: flood_loss_label(new, &machines[from..]),
""")
sub(F, """/// Tells the player about trucks a flood took""", """/// `lost` vehicles went, `machines` of them construction machines.
fn flood_loss_label(lost: u64, machines: &[crate::economy::logistics::orders::model::MachineKind]) -> String {
    let trucks = lost.saturating_sub(machines.len() as u64);
    let mut parts = Vec::new();
    if trucks > 0 {
        parts.push(format!("{trucks} truck{}", if trucks == 1 { "" } else { "s" }));
    }
    if !machines.is_empty() {
        let kinds: Vec<&str> = machines.iter().map(|k| k.label()).collect();
        let s = if machines.len() == 1 { "" } else { "s" };
        parts.push(format!("{} machine{s} ({})", machines.len(), kinds.join(", ")));
    }
    format!("Flood took {}", parts.join(" and "))
}

/// Tells the player about trucks a flood took""")
sub(F, """    #[test]
    fn puddles_do_nothing""", """    #[test]
    fn a_lost_machine_is_named_as_one() {
        use crate::economy::logistics::orders::model::MachineKind;
        assert_eq!(flood_loss_label(1, &[]), "Flood took 1 truck");
        assert_eq!(flood_loss_label(1, &[MachineKind::Grader]), "Flood took 1 machine (Grader)");
        assert_eq!(flood_loss_label(3, &[MachineKind::Dozer]), "Flood took 2 trucks and 1 machine (Bulldozer)");
    }

    #[test]
    fn puddles_do_nothing""")

B = "economy/logistics/orders/vehicle_blast.rs"
sub(B, """    push_player_event_row(
        &mut log,""", """    let what = match sim.sim.vehicles.get(&id).map(|v| v.mode) {
        Some(VehicleMode::Machine { kind, .. }) => format!("machine {} ({})", id.0, kind.label()),
        _ => format!("truck {}", id.0),
    };
    push_player_event_row(
        &mut log,""")
sub(B, """            label: format!("Blast hit truck {}, {}{more}", id.0, damage.label()),""",
 """            label: format!("Blast hit {what}, {}{more}", damage.label()),""")
