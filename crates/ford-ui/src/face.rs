//! A connector's face, shown while the pointer is on its name in a wiring diagram: Ford's face drawing (from its
//! Connector Viewer) redrawn in the app's colors, the pin the diagram shows it at highlighted, and that pin's
//! circuit, wire color, gauge and what it's for. Read from Ford once per connector (ford::wiring::Connector).
//! Clicking the connector opens it big ([`enlarged`]): the face, every pin (click one to light it up) and a way to
//! its location view.

use iced::widget::image::Handle;
use std::rc::Rc;

use iced::widget::{
    Column, Row, Space, button, column, container, horizontal_space, image, mouse_area, row, text, tooltip,
};
use iced::{Alignment, Element, Length, Point, Rectangle, Size};
use ui_kit::scroll::scrollable;
use ui_kit::style;

use ford::wiring::{Connector, Pin};

/// How big each face is drawn at most (in the window's units)
pub const FACE_MAX: Size = Size::new(260.0, 190.0);
/// How wide the card is
pub const CARD_W: f32 = 300.0;
/// The enlarged view: how big its face is drawn at most, and how wide it is
pub const BIG_MAX: Size = Size::new(600.0, 340.0);
pub const BIG_W: f32 = 680.0;

/// The app's colors for a face drawing
struct Colors {
    ink: &'static str,
    paper: &'static str,
    unused: &'static str,
    unused_text: &'static str,
    accent: &'static str,
    /// A second pin picked in the big view
    second: &'static str,
}

fn colors(dark: bool) -> Colors {
    if dark {
        Colors {
            ink: "#e7eaee",
            paper: "#1d2126",
            unused: "#4a5059",
            unused_text: "#9aa3ad",
            accent: "#4a8fe0",
            second: "#e8833a",
        }
    } else {
        Colors {
            ink: "#16191d",
            paper: "#ffffff",
            unused: "#c9ced4",
            unused_text: "#5d6670",
            accent: "#1a5fb4",
            second: "#c2410c",
        }
    }
}

/// Takes out every `name="…"` attribute (Ford's mouse handlers)
fn drop_attr(svg: &str, name: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    let key = format!(" {name}=\"");
    while let Some(i) = rest.find(&key) {
        out.push_str(&rest[..i]);
        let after = &rest[i + key.len()..];
        match after.find('"') {
            Some(e) => rest = &after[e + 1..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Ford's face drawing made ready to draw in the app's colors, `pin` highlighted: its size set from its view box,
/// its mouse handlers out, black and white swapped for the app's ink and paper, unused pins dimmed
pub fn themed(svg: &str, pin: &str, dark: bool) -> Option<String> {
    themed_with(svg, pin, "", dark)
}

/// [`themed`], with a second pin lit too (in its own color)
pub fn themed_with(svg: &str, pin: &str, second: &str, dark: bool) -> Option<String> {
    let c = colors(dark);
    let start = svg.find("<svg")?;
    let end = svg.rfind("</svg>").map(|i| i + 6).unwrap_or(svg.len());
    let mut s = svg[start..end].to_string();
    for name in ["onmouseover", "onmouseout", "onclick"] {
        s = drop_attr(&s, name);
    }
    // the size, from the view box (Ford's says 100%, which a drawing on its own can't be)
    let head_end = s.find('>')?;
    let head = &s[..head_end];
    let vb = head
        .find("viewBox=\"")
        .map(|i| &head[i + 9..])
        .and_then(|r| r.split('"').next())
        .map(|v| v.split([' ', ',']).filter_map(|n| n.parse::<f32>().ok()).collect::<Vec<_>>())
        .filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0)?;
    let mut new_head = drop_attr(&drop_attr(head, "width"), "height");
    if !new_head.contains("xmlns=") {
        new_head.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
    }
    new_head.push_str(&format!(" width=\"{}\" height=\"{}\"", vb[2], vb[3]));
    s = format!("{new_head}{}", &s[head_end..]);
    // the app's colors
    s = s
        .replace("stroke=\"black\"", &format!("stroke=\"{}\"", c.ink))
        .replace("fill=\"black\"", &format!("fill=\"{}\"", c.ink))
        .replace("fill=\"white\"", &format!("fill=\"{}\"", c.paper))
        .replace("stroke=\"#aaaaaa\"", &format!("stroke=\"{}\"", c.unused))
        .replace("fill=\"#aaaaaa\"", &format!("fill=\"{}\"", c.unused))
        .replace("fill=\"#606060\"", &format!("fill=\"{}\"", c.unused_text));
    // the pins: filled with the accent (the second one its own color), their numbers white
    for (pin, accent) in [(second.trim(), c.second), (pin.trim(), c.accent)] {
        if pin.is_empty() {
            continue;
        }
        let ids = [format!("id=\"PIN_{pin}\""), format!("id=\"PIN_{}\"", pin.trim_start_matches('0'))];
        if let Some(i) = ids.iter().find_map(|id| s.find(id.as_str())) {
            let open = s[..i].rfind("<g").unwrap_or(i);
            let close = s[i..].find("</g>").map(|n| i + n).unwrap_or(s.len());
            let part = s[open..close]
                // (the number through a stand-in, since the paper may be white too)
                .replace(&format!("fill=\"{}\"", c.ink), "fill=\"@number\"")
                .replace(&format!("fill=\"{}\"", c.unused_text), "fill=\"@number\"")
                .replace(&format!("fill=\"{}\"", c.paper), &format!("fill=\"{accent}\""))
                .replace(&format!("fill=\"{}\"", c.unused), &format!("fill=\"{accent}\""))
                .replace(&format!("stroke=\"{}\"", c.ink), &format!("stroke=\"{accent}\""))
                .replace("fill=\"@number\"", "fill=\"#ffffff\"");
            s.replace_range(open..close, &part);
        }
    }
    Some(s)
}

/// Each face drawn (none for a face that has no drawing), for the hover card
pub fn render(conn: &Connector, pin: &str, dark: bool) -> Vec<(Handle, Size)> {
    render_at(conn, pin, dark, FACE_MAX)
}

/// Each face drawn, at most `room` in all
pub fn render_at(conn: &Connector, pin: &str, dark: bool, room: Size) -> Vec<(Handle, Size)> {
    let n = conn.faces.iter().filter(|f| !f.svg.is_empty()).count().max(1) as f32;
    // (two faces side by side: half as wide each)
    let max = Size::new(room.width / n - if n > 1.0 { 6.0 } else { 0.0 }, room.height);
    conn.faces
        .iter()
        .filter_map(|f| themed(&f.svg, pin, dark))
        .filter_map(|svg| crate::paper::render_svg(&svg, max))
        .collect()
}

/// What a face card is showing
pub enum Shown<'a> {
    Loading,
    Failed(String),
    Ready(&'a Connector, &'a [(Handle, Size)]),
}

/// The connector's name, what it is, and its color and harness
fn heading<'a, M: 'a>(conn: &'a Connector, size: u16) -> Column<'a, M> {
    let mut head = row![text(conn.number.clone()).size(size).font(style::BOLD)]
        .spacing(8)
        .align_y(iced::Alignment::Center);
    if !conn.description.is_empty() {
        head = head.push(text(conn.description.clone()).size(size - 3).style(style::muted));
    }
    let mut c = column![head].spacing(2);
    let mut meta = Vec::new();
    if !conn.color.is_empty() {
        meta.push(format!("Color {}", conn.color));
    }
    if let Some(h) = conn.faces.iter().map(|f| f.harness.as_str()).find(|h| !h.is_empty()) {
        meta.push(format!("Harness {h}"));
    }
    if !meta.is_empty() {
        c = c.push(text(meta.join(" · ")).size(11).style(style::muted));
    }
    c
}

/// The faces drawn, side by side
fn pictures<'a, M: 'a>(faces: &'a [(Handle, Size)]) -> Element<'a, M> {
    let pics = faces
        .iter()
        .map(|(h, s)| image(h.clone()).width(s.width).height(s.height).into())
        .collect::<Vec<Element<'a, M>>>();
    container(Row::with_children(pics).spacing(12)).center_x(Length::Fill).padding(4).into()
}

/// A pin's circuit, wire color, gauge and what it's for (nothing for no pin)
fn pin_about<'a, M: 'a>(conn: &Connector, pin: &str) -> Option<Element<'a, M>> {
    if pin.is_empty() {
        return None;
    }
    Some(match conn.pin(pin) {
        Some(p) if p.circuit.is_empty() => text(format!("Pin {pin} · not used")).size(13).font(style::BOLD).into(),
        Some(p) => {
            let mut wire = format!("Pin {} · {}", p.cavity, p.circuit);
            if !p.color.is_empty() {
                wire.push_str(&format!(" ({})", p.color));
            }
            if !p.gauge.is_empty() {
                wire.push_str(&format!(" · {} ga", p.gauge));
            }
            let mut about = column![text(wire).size(13).font(style::BOLD)].spacing(2);
            if !p.function.is_empty() {
                about = about.push(text(p.function.clone()).size(12));
            }
            if !p.qualifier.is_empty() {
                about = about.push(text(p.qualifier.clone()).size(11).style(style::muted));
            }
            about.into()
        }
        None => text(format!("Pin {pin}")).size(13).font(style::BOLD).into(),
    })
}

/// The card: the connector, its face(s) with the pin highlighted, and the pin's details
pub fn card<'a, M: 'a>(name: &'a str, pin: &'a str, shown: Shown<'a>) -> Element<'a, M> {
    let mut c = Column::new().spacing(8).width(Length::Fill);
    match shown {
        Shown::Loading => {
            c = c
                .push(text(name).size(15).font(style::BOLD))
                .push(text("Loading the connector's face…").size(12).style(style::muted));
        }
        Shown::Failed(e) => {
            c = c
                .push(text(name).size(15).font(style::BOLD))
                .push(text(format!("Couldn't load its face ({e})")).size(12).style(style::muted));
        }
        Shown::Ready(conn, faces) => {
            c = c.push(heading(conn, 15));
            if !faces.is_empty() {
                c = c.push(pictures(faces));
            }
            if let Some(about) = pin_about(conn, pin) {
                c = c.push(about);
            }
        }
    }
    container(c).padding(12).width(CARD_W).style(style::floating_card).into()
}

/// A face drawn for the big view: the picture, its size, and where each pin is on it (its cavity, and its box)
#[derive(Debug, Clone)]
pub struct Pic {
    pub handle: Handle,
    pub size: Size,
    pub pins: Vec<(String, Rectangle)>,
}

impl Pic {
    /// The pin at a point on the picture (the smallest box under it)
    pub fn pin_at(&self, at: Point) -> Option<&str> {
        self.pins
            .iter()
            .filter(|(_, r)| r.expand(1.5).contains(at))
            .min_by(|a, b| (a.1.width * a.1.height).total_cmp(&(b.1.width * b.1.height)))
            .map(|(c, _)| c.as_str())
    }
}

/// Each face drawn big, `pin` lit and `second` too
pub fn render_big(conn: &Connector, pin: &str, second: &str, dark: bool) -> Vec<Pic> {
    let n = conn.faces.iter().filter(|f| !f.svg.is_empty()).count().max(1) as f32;
    let max = Size::new(BIG_MAX.width / n - if n > 1.0 { 6.0 } else { 0.0 }, BIG_MAX.height);
    conn.faces
        .iter()
        .filter_map(|f| themed_with(&f.svg, pin, second, dark))
        .filter_map(|svg| {
            let (handle, size, pins) = crate::paper::render_svg_marked(&svg, max, "PIN_")?;
            Some(Pic { handle, size, pins })
        })
        .collect()
}

/// What the big view sends: the pointer over a face (which, and where on it), off it, and a click on it; a pin
/// picked from the list
pub struct BigMsgs<M> {
    pub moved: Rc<dyn Fn(usize, Point) -> M>,
    pub left: M,
    pub pressed: M,
    pub pick: Rc<dyn Fn(String) -> M>,
    pub close: M,
}

/// A little colored dot (which pin's which color)
fn dot<'a, M: 'a>(second: bool) -> Element<'a, M> {
    container(Space::new(8, 8))
        .style(move |t: &iced::Theme| {
            let dark = t.extended_palette().is_dark;
            let c = colors(dark);
            let hex = if second { c.second } else { c.accent };
            let v = u32::from_str_radix(&hex[1..], 16).unwrap_or(0);
            container::Style {
                background: Some(iced::Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8).into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
        .into()
}

/// The little card by the pointer: the pin, its circuit and what it's for
fn pin_tip<'a, M: 'a>(conn: &Connector, cavity: &str) -> Element<'a, M> {
    let p = conn.pin(cavity);
    let mut c = Column::new().spacing(2).max_width(260);
    match p {
        Some(p) if !p.circuit.is_empty() => {
            let mut wire = format!("Pin {} · {}", p.cavity, p.circuit);
            if !p.color.is_empty() {
                wire.push_str(&format!(" ({})", p.color));
            }
            c = c.push(text(wire).size(12).font(style::BOLD));
            if !p.function.is_empty() {
                c = c.push(text(p.function.clone()).size(12));
            }
        }
        Some(_) => c = c.push(text(format!("Pin {cavity} · not used")).size(12).font(style::BOLD)),
        None => c = c.push(text(format!("Pin {cavity}")).size(12).font(style::BOLD)),
    }
    container(c).padding([6, 10]).style(style::floating_card).into()
}

/// The enlarged view (a connector clicked): the connector, its face big with `pin` lit (and `second`, a pin clicked
/// on the face or the list), the pin under the pointer's details by it, every pin, and `footer` (its location view)
/// at the bottom
#[allow(clippy::too_many_arguments)]
pub fn enlarged<'a, M: Clone + 'a>(
    name: &'a str,
    pin: &'a str,
    second: &'a str,
    over: Option<(usize, &'a str)>,
    conn: Result<Option<&'a Connector>, String>,
    pics: &'a [Pic],
    msgs: BigMsgs<M>,
    footer: Element<'a, M>,
) -> Element<'a, M> {
    let x = button(style::symbol("✕").size(14))
        .padding([4, 10])
        .style(style::ghost)
        .on_press(msgs.close.clone());
    let mut c = Column::new().spacing(12).width(Length::Fill);
    let conn = match conn {
        Ok(Some(conn)) => conn,
        other => {
            let say = match other {
                Err(e) => format!("Couldn't load its face ({e})"),
                _ => "Loading the connector's face…".into(),
            };
            c = c
                .push(row![text(name).size(20).font(style::BOLD), horizontal_space(), x].align_y(Alignment::Center))
                .push(container(text(say).size(13).style(style::muted)).padding([40, 0]).center_x(Length::Fill))
                .push(footer);
            return container(c).padding(18).width(BIG_W).style(style::floating_card).into();
        }
    };
    c = c.push(row![heading(conn, 20), horizontal_space(), x].align_y(Alignment::Start));
    if !pics.is_empty() {
        let mut faces = Row::new().spacing(12);
        for (i, p) in pics.iter().enumerate() {
            let moved = msgs.moved.clone();
            let face = mouse_area(image(p.handle.clone()).width(p.size.width).height(p.size.height))
                .on_move(move |at| moved(i, at))
                .on_exit(msgs.left.clone())
                .on_press(msgs.pressed.clone())
                .interaction(match over {
                    Some((f, _)) if f == i => iced::mouse::Interaction::Pointer,
                    _ => iced::mouse::Interaction::Idle,
                });
            let tip: Element<'a, M> = match over {
                Some((f, cavity)) if f == i => pin_tip(conn, cavity),
                _ => Space::new(0, 0).into(),
            };
            faces = faces.push(tooltip(face, tip, tooltip::Position::FollowCursor).gap(14));
        }
        c = c.push(
            column![
                container(faces).center_x(Length::Fill).padding(4),
                text("Point at a pin for what it's for · click one to light it up too")
                    .size(11)
                    .style(style::muted)
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        );
    }
    let mut about = Column::new().spacing(8);
    if let Some(a) = pin_about(conn, pin) {
        about = about.push(row![dot(false), a].spacing(8).align_y(Alignment::Start));
    }
    if !second.is_empty() && second.trim_start_matches('0') != pin.trim_start_matches('0') {
        if let Some(a) = pin_about(conn, second) {
            about = about.push(row![dot(true), a].spacing(8).align_y(Alignment::Start));
        }
    }
    c = c.push(about);
    let pins: Vec<&Pin> = if conn.pins.is_empty() {
        conn.faces.iter().flat_map(|f| f.pins.iter()).collect()
    } else {
        conn.pins.iter().collect()
    };
    if !pins.is_empty() {
        let head = |s: &'a str, w: Length| text(s).size(11).style(style::muted).width(w);
        let cols = |m, a, b, cc, d, e| row![m, a, b, cc, d, e].spacing(10).align_y(Alignment::Center);
        let same = |a: &str, b: &str| {
            let a = a.trim().trim_start_matches('0');
            !a.is_empty() && a == b.trim().trim_start_matches('0')
        };
        let mut list = Column::new().spacing(1);
        for p in pins {
            let (first, two) = (same(&p.cavity, pin), same(&p.cavity, second));
            let used = !p.circuit.is_empty();
            let tone = |t: iced::widget::Text<'a>| if used { t } else { t.style(style::muted) };
            let mark: Element<'a, M> = if first {
                dot(false)
            } else if two {
                dot(true)
            } else {
                Space::new(8, 8).into()
            };
            let r = cols(
                mark,
                tone(text(p.cavity.clone()).size(12).font(style::BOLD).width(32)),
                tone(text(if used { p.circuit.clone() } else { "not used".into() }).size(12).width(90)),
                tone(text(p.color.clone()).size(12).width(70)),
                tone(text(p.gauge.clone()).size(12).width(44)),
                tone(text(p.function.clone()).size(12).width(Length::Fill)),
            );
            list = list.push(
                button(r)
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(style::list_item(first || two))
                    .on_press((msgs.pick)(p.cavity.clone())),
            );
        }
        c = c.push(
            column![
                container(cols(
                    Space::new(8, 1).into(),
                    head("Pin", Length::Fixed(32.0)),
                    head("Circuit", Length::Fixed(90.0)),
                    head("Color", Length::Fixed(70.0)),
                    head("Gauge", Length::Fixed(44.0)),
                    head("What it's for", Length::Fill),
                ))
                .padding([0, 8]),
                scrollable(list).height(Length::Fixed(170.0)),
            ]
            .spacing(4),
        );
    }
    c = c.push(footer);
    container(c).padding(18).width(BIG_W).style(style::floating_card).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACE: &str = r##"<svg id="svgDoc" xmlns:xlink="http://www.w3.org/1999/xlink" width="100%" height="100%" viewBox="-23.5 -12.25 63.917 95">
      <g id="CONNECTOR_GRAPHIC"><polyline points="0,0 1,1" stroke="black" fill="none"></polyline></g>
      <g onmouseout="doOut(evt, '1');" onmouseover="doOver(evt,'1','CDC35')" id="PIN_1">
        <circle r="6" cy="4" cx="22" stroke="black" fill="white" id="PIN_GRAPHIC_1"></circle>
        <text fill="black" y="7" x="20" font-size="8">1</text>
      </g>
      <g id="PIN_5"><circle r="6" stroke="#aaaaaa" fill="#aaaaaa"></circle><text fill="#606060">5</text></g>
    </svg>"##;

    #[test]
    fn themes_and_highlights() {
        let s = themed(FACE, "1", false).unwrap();
        assert!(!s.contains("onmouseover") && !s.contains("100%"));
        assert!(s.contains("width=\"63.917\" height=\"95\""));
        assert!(s.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        // pin 1 filled with the accent, its number white; the outline in the ink
        let pin1 = &s[s.find("id=\"PIN_1\"").unwrap()..];
        let pin1 = &pin1[..pin1.find("</g>").unwrap()];
        assert!(pin1.contains("fill=\"#1a5fb4\"") && pin1.contains("fill=\"#ffffff\""));
        assert!(s.contains("polyline points=\"0,0 1,1\" stroke=\"#16191d\""));
        // pin 5 dimmed, not highlighted
        assert!(s.contains("fill=\"#c9ced4\""));
        // and it draws
        assert!(crate::paper::render_svg(&s, FACE_MAX).is_some());
        // a second pin in its own color, the first still lit
        let two = themed_with(FACE, "1", "5", false).unwrap();
        assert!(two.contains("fill=\"#c2410c\"") && two.contains("fill=\"#1a5fb4\""));
        // where the pins are on the picture (pin 1's circle: x 16 to 28 of the box's -23.5 to 40.4)
        let (_, size, pins) = crate::paper::render_svg_marked(&two, Size::new(639.17, 950.0), "PIN_").unwrap();
        assert!((size.width - 639.17).abs() < 0.5, "{size:?}");
        let one = pins.iter().find(|(c, _)| c == "1").expect("pin 1").1;
        assert!((one.x - 395.0).abs() < 3.0 && (one.width - 120.0).abs() < 3.0, "{one:?}");
        let pic = Pic { handle: Handle::from_rgba(1, 1, vec![0; 4]), size, pins };
        assert_eq!(pic.pin_at(Point::new(one.center_x(), one.center_y())), Some("1"));
    }
}