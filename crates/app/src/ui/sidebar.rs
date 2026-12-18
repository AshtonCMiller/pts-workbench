//! The sidebar: your ROs, grouped by where they are (Unassigned in Dispatch, folded away until opened; then
//! Inspection, Approval, Repair, Review, Done). An RO open in the Workbench has its × to close it, and the one you're
//! on shows its lines under it, right where it is in its group. ROs added by hand (not on your list) go in their
//! group too, marked "Not on your list".

use iced::widget::{Row, Space, button, column, container, horizontal_space, row, text, text_input};
// scrolling that glides (crates/ui-kit)
use iced::{Alignment, Element, Length};
use ui_kit::scroll::scrollable;
use xtime::dashboard::AssignedRo;
use xtime_ui::my_ros::{STAGES, SpiffBadge, separator, stage, status_tags, vehicle_name};

use super::style;
use crate::app::{AddRo, App, Message, add_ro_id};
use ui_kit::pill;

/// How wide My ROs is
pub const WIDTH: f32 = 320.0;

pub fn view(app: &App) -> Element<'_, Message> {
    let head = |t: String| text(t).size(11).font(style::BOLD).style(style::muted);
    let add = button(text("+ Add an RO").size(12))
        .padding([2, 8])
        .style(style::ghost)
        .on_press(Message::AddRo(app.add_ro.is_none()));

    // your ROs, and any open that aren't (added by hand): each once, yours as your list has them
    let mut ros: Vec<(&AssignedRo, bool)> = app.my_ros.iter().map(|r| (r, true)).collect();
    for ws in &app.open {
        if !app.my_ros.iter().any(|r| r.ro == ws.ro.ro) {
            ros.push((&ws.ro, false));
        }
    }

    let mut list = column![row![head(format!("MY ROS  {}", ros.len())), horizontal_space(), add].align_y(Alignment::Center)].spacing(4);
    if let Some(a) = &app.add_ro {
        list = list.push(add_form(a));
    }

    // ROs in Dispatch nobody has yet (folded away until opened): Accept makes one yours (it goes to Inspection)
    if !app.dispatch.is_empty() {
        let open = app.show_dispatch;
        list = list.push(
            button(
                row![
                    style::symbol(if open { "▾" } else { "▸" }).size(11).style(style::muted),
                    head(format!("UNASSIGNED  {}", app.dispatch.len())),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([6, 2])
            .style(button::text)
            .on_press(Message::ToggleDispatch),
        );
        if open {
            for r in dispatch_order(&app.dispatch) {
                list = list.push(dispatch_item(app, r));
            }
        }
    }

    // then by where they are: Inspection, Approval, Repair, Review, Done (empty groups left out)
    let spiffs = app.spiff_badges();
    for (i, name) in STAGES.iter().enumerate() {
        let group: Vec<&(&AssignedRo, bool)> = ros.iter().filter(|(r, _)| stage(r.mode) == i).collect();
        if group.is_empty() {
            continue;
        }
        list = list.push(separator(name, group.len()));
        for (r, on_list) in group {
            list = list.push(ro_item(app, r, *on_list, spiffs.get(&r.ro)));
        }
    }
    if ros.is_empty() && app.add_ro.is_none() {
        list = list.push(
            text(if app.ros_loaded_at.is_some() {
                "No ROs assigned to you right now."
            } else {
                "Your ROs show here once Xtime's signed in."
            })
            .size(13)
            .style(style::muted),
        );
    }
    list = list.push(Space::with_height(8));
    container(scrollable(list.padding(10)).height(Length::Fill).remember("sidebar"))
        .width(WIDTH)
        .height(Length::Fill)
        .style(style::panel)
        .into()
}

/// One of your ROs: where it is, its parts, what it's waiting on, its spiff. Open in the Workbench: its × to close
/// it; the one you're on: its lines under it (to flag, change their hours…).
fn ro_item<'a>(app: &'a App, r: &'a AssignedRo, on_list: bool, spiff: Option<&SpiffBadge>) -> Element<'a, Message> {
    let open = app.open.iter().any(|w| w.ro.ro == r.ro);
    let selected = open && app.selected.as_deref() == Some(r.ro.as_str());
    let mut tags = Row::new().spacing(4);
    for (label, color) in status_tags(r) {
        tags = tags.push(pill(label, color));
    }
    match spiff {
        Some(SpiffBadge::Spiffed) => tags = tags.push(pill("Spiffed", [0x15, 0x80, 0x3d])),
        Some(SpiffBadge::Available(total)) => tags = tags.push(pill(format!("Spiff ${total:.2}"), [0x0e, 0x74, 0x90])),
        None => {}
    }
    if !on_list && app.ros_loaded_at.is_some() {
        tags = tags.push(pill("Not on your list", [0x5d, 0x66, 0x70]));
    }
    let mut title = row![text(format!("RO {}", r.ro)).font(style::BOLD)].spacing(8);
    if !r.tag.is_empty() {
        title = title.push(text(format!("Tag {}", r.tag)).style(style::muted));
    }
    let card = button(column![title, text(vehicle_name(r)).size(13), tags.wrap()].spacing(4))
        .width(Length::Fill)
        .padding(8)
        .style(style::list_item(selected))
        .on_press(Message::OpenRo(r.ro.clone()));
    let item: Element<'a, Message> = if open {
        row![
            card,
            button(text("×"))
                .padding([2, 8])
                .style(button::text)
                .on_press(Message::CloseRo(r.ro.clone())),
        ]
        .align_y(Alignment::Center)
        .into()
    } else {
        card.into()
    };
    if !selected {
        return item;
    }
    column![item, super::lines::panel(app, &r.ro, app.hours.ro_summary(&r.ro))]
        .spacing(4)
        .into()
}

/// Which group an RO's tag puts it in: T and 4 digits (T8888) first, then T and 3 digits (T777), then the rest
fn tag_group(tag: &str) -> u8 {
    let t = tag.trim();
    let digits = t
        .strip_prefix(['T', 't'])
        .filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
        .map(str::len);
    match digits {
        Some(4) => 0,
        Some(3) => 1,
        _ => 2,
    }
}

/// The Dispatch list's order: by tag group, then the highest RO number first
fn dispatch_order(list: &[xtime::dashboard::AssignedRo]) -> Vec<&xtime::dashboard::AssignedRo> {
    let mut out: Vec<&xtime::dashboard::AssignedRo> = list.iter().collect();
    let number = |ro: &str| ro.trim().parse::<u64>().ok();
    out.sort_by(|a, b| {
        tag_group(&a.tag)
            .cmp(&tag_group(&b.tag))
            // numbers highest first; anything not a number after them, by its text
            .then_with(|| match (number(&a.ro), number(&b.ro)) {
                (Some(x), Some(y)) => y.cmp(&x),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => b.ro.cmp(&a.ro),
            })
    });
    out
}

/// An RO in Dispatch with no technician, and Accept (asked once more before it's done: it can't be taken back here)
fn dispatch_item<'a>(app: &'a App, r: &'a xtime::dashboard::AssignedRo) -> Element<'a, Message> {
    let asking = app.accept_ask.as_deref() == Some(r.ro.as_str());
    let accepting = app.accepting.as_deref() == Some(r.ro.as_str());
    let mut info = column![
        row![
            text(format!("RO {}", r.ro)).font(style::BOLD),
            text(if r.tag.is_empty() {
                String::new()
            } else {
                format!("Tag {}", r.tag)
            })
            .style(style::muted)
        ]
        .spacing(8),
        text(xtime_ui::my_ros::vehicle_name(r)).size(13),
    ]
    .spacing(2);
    if !r.dash.advisor_name.is_empty() {
        info = info.push(text(format!("Advisor: {}", r.dash.advisor_name)).size(12).style(style::muted));
    }
    let body: Element<'a, Message> = if asking {
        column![
            info,
            text(format!("Accept RO {}? It becomes yours and goes to Inspection.", r.ro)).size(12),
            row![
                horizontal_space(),
                button(text("Cancel").size(12))
                    .padding([4, 10])
                    .style(style::ghost)
                    .on_press(Message::AskAccept(None)),
                button(text("Accept").size(12).font(style::BOLD))
                    .padding([4, 14])
                    .style(button::primary)
                    .on_press(Message::AcceptRo(r.ro.clone())),
            ]
            .spacing(6),
        ]
        .spacing(6)
        .into()
    } else {
        row![
            info.width(Length::Fill),
            button(text(if accepting { "Accepting…" } else { "Accept" }).size(12).font(style::BOLD))
                .padding([4, 12])
                .style(button::primary)
                .on_press_maybe((app.accepting.is_none()).then(|| Message::AskAccept(Some(r.ro.clone())))),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };
    container(body).padding(8).width(Length::Fill).style(style::card).into()
}

/// "Add an RO": its number (Xtime is asked for the rest), and its VIN when Xtime can't say
fn add_form(a: &AddRo) -> Element<'_, Message> {
    let mut c = column![
        text_input("RO number", &a.ro)
            .id(add_ro_id())
            .on_input(Message::AddRoNumber)
            .on_submit(Message::SubmitAddRo)
            .padding(6)
            .size(13),
    ]
    .spacing(6);
    if a.ask_vin {
        c = c.push(
            text_input("VIN (optional when Xtime has it)", &a.vin)
                .on_input(Message::AddRoVin)
                .on_submit(Message::SubmitAddRo)
                .padding(6)
                .size(13)
                .font(style::MONO),
        );
    }
    if a.looking {
        c = c.push(text(format!("Looking up RO {} in Xtime…", a.ro)).size(12).style(style::muted));
    } else if let Some(e) = &a.error {
        c = c.push(text(e.as_str()).size(12).color(iced::Color::from_rgb8(0xdc, 0x26, 0x26)));
    } else {
        c = c.push(
            text("Any RO, not just yours: it's kept up to date from Xtime (lines, approvals, parts) while it's open.")
                .size(12)
                .style(style::muted),
        );
    }
    c = c.push(
        row![
            horizontal_space(),
            button(text("Cancel").size(12))
                .padding([4, 10])
                .style(style::ghost)
                .on_press(Message::AddRo(false)),
            button(text("Add").size(12).font(style::BOLD))
                .padding([4, 14])
                .style(button::primary)
                .on_press_maybe((!a.ro.trim().is_empty() && !a.looking).then_some(Message::SubmitAddRo)),
        ]
        .spacing(6),
    );
    container(c).padding(10).width(Length::Fill).style(style::card).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_order_by_tag_then_ro() {
        let ro = |ro: &str, tag: &str| xtime::dashboard::AssignedRo {
            ro: ro.into(),
            tag: tag.into(),
            ..Default::default()
        };
        let list = vec![
            ro("820100", "T777"),
            ro("820300", "AB12"),
            ro("820200", "T8888"),
            ro("820500", "T8001"),
            ro("820400", "T123"),
            ro("820600", ""),
        ];
        let order: Vec<&str> = dispatch_order(&list).iter().map(|r| r.ro.as_str()).collect();
        assert_eq!(order, ["820500", "820200", "820400", "820100", "820600", "820300"]);
    }
}

/// How wide the strip with the sidebar's button is
const HANDLE_WIDTH: f32 = 34.0;

/// The sidebar's own button, in a slim strip right beside it (so it slides with it, and sits at the left edge while
/// it's put away): a little sidebar picture, its side panel filled in while My ROs is showing
pub fn handle(app: &App) -> Element<'_, Message> {
    let open = app.sidebar;
    let icon = iced::widget::canvas(SidebarIcon { open }).width(18).height(18);
    let btn = button(icon).padding(5).style(style::tab(false)).on_press(Message::ToggleSidebar);
    let tip = container(text(if open { "Hide My ROs" } else { "Show My ROs" }).size(12))
        .padding([4, 8])
        .style(style::floating_card);
    container(
        iced::widget::tooltip(btn, tip, iced::widget::tooltip::Position::Right)
            .gap(6.0)
            .snap_within_viewport(true),
    )
    .width(HANDLE_WIDTH)
    .height(Length::Fill)
    .padding(iced::Padding {
        top: 8.0,
        right: 3.0,
        bottom: 0.0,
        left: 3.0,
    })
    .into()
}

/// A window outline with a panel down its left side: the panel filled in (blue) when the sidebar's open
struct SidebarIcon {
    open: bool,
}

impl<M> iced::widget::canvas::Program<M> for SidebarIcon {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke};
        use iced::{Point, Size};
        let c = style::colors(theme);
        let ink = if self.open { c.accent } else { c.muted };
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let pad = 1.5;
        let outline = Path::rounded_rectangle(
            Point::new(pad, pad + 1.0),
            Size::new(w - pad * 2.0, h - pad * 2.0 - 2.0),
            3.0.into(),
        );
        // the side panel, about a third of the way across
        let split = pad + (w - pad * 2.0) * 0.36;
        if self.open {
            let panel = Path::rounded_rectangle(
                Point::new(pad + 1.5, pad + 2.5),
                Size::new(split - pad - 2.0, h - pad * 2.0 - 5.0),
                1.5.into(),
            );
            frame.fill(&panel, ink);
        }
        let stroke = Stroke::default().with_color(ink).with_width(1.5);
        frame.stroke(&outline, stroke);
        frame.stroke(&Path::line(Point::new(split, pad + 1.0), Point::new(split, h - pad - 1.0)), stroke);
        vec![frame.into_geometry()]
    }
}