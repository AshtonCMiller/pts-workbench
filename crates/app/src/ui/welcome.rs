//! The welcome screen (crate::welcome): over the whole window, lifting away to the app. Laid out as designed: the
//! app's name and version at the top, a big greeting, Today (your ROs, your hours, ROs waiting on parts), the
//! diagnostic software on this computer against Ford's newest, then "Show this when Workbench opens" and Continue.

use chrono::{Datelike, Local, TimeZone, Timelike};
use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke};
use iced::widget::text::Wrapping;
use iced::widget::{button, checkbox, column, container, horizontal_space, row, text};
use iced::{Alignment, Border, Color, Element, Length, Point, Rectangle, Renderer, Theme, mouse};

use super::{anim, style};
use crate::app::{App, Message};
use crate::welcome::{Check, Program, Status, Welcome, greeting};

/// The green and amber of "Up to date" and "Update available" (light / dark)
fn ok_color(dark: bool) -> Color {
    if dark {
        Color::from_rgb8(0x4a, 0xde, 0x80)
    } else {
        Color::from_rgb8(0x16, 0x65, 0x34)
    }
}
fn warn_color(dark: bool) -> Color {
    if dark {
        Color::from_rgb8(0xfb, 0xbf, 0x24)
    } else {
        Color::from_rgb8(0x92, 0x40, 0x0e)
    }
}

/// The screen (none when it isn't up)
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let w = app.welcome.as_ref()?;
    let dark = app.theme().extended_palette().is_dark;
    let now = Local::now();

    let top = row![
        container(text("W").size(13).font(style::BOLD).color(Color::WHITE))
            .width(30)
            .height(30)
            .center_x(30)
            .center_y(30)
            .style(|t: &Theme| container::Style {
                background: Some(style::colors(t).accent.into()),
                border: Border {
                    radius: 8.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }),
        text("Workbench").size(15).font(style::BOLD),
        horizontal_space(),
        text(format!("v{}", env!("CARGO_PKG_VERSION"))).size(13).style(style::muted),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let first_name = app.settings.name.split_whitespace().next().unwrap_or("").to_string();
    let hello = if first_name.is_empty() {
        greeting(now.hour()).to_string()
    } else {
        format!("{}, {first_name}", greeting(now.hour()))
    };
    let greet = column![
        text(hello).size(52).font(style::BOLD),
        text(now.format("%A, %B %-d").to_string()).size(17).style(style::muted),
    ]
    .spacing(8);

    let body = column![greet, today(app), software(w, dark)].spacing(34).max_width(1080);

    let show = checkbox("Show this when Workbench opens", !app.settings.welcome_off)
        .on_toggle(|on| Message::WelcomeShowOnStart(on))
        .size(16)
        .text_size(13);
    let bottom = row![show, horizontal_space()].spacing(14).align_y(Alignment::Center).push(
        button(text("Continue to Workbench").size(15).font(style::BOLD))
            .padding([12, 26])
            .style(button::primary)
            .on_press(Message::WelcomeContinue),
    );

    let screen = column![
        top,
        container(anim::page(body, anim::Phase::Entering(w.since)))
            .height(Length::Fill)
            .center_y(Length::Fill),
        container(bottom).max_width(1080),
    ]
    .padding([36, 64])
    .spacing(24);

    let shown = container(screen).width(Length::Fill).height(Length::Fill).style(style::page);
    Some(anim::curtain(shown, w.lifting).into())
}

/// A small tile of Today
fn tile<'a>(label: &'a str, value: String, note: String) -> Element<'a, Message> {
    container(
        column![
            text(label).size(12).style(style::muted),
            text(value).size(26).font(style::BOLD),
            text(note).size(12).style(style::muted),
        ]
        .spacing(4),
    )
    .padding([16, 18])
    .width(Length::Fill)
    .style(|t: &Theme| container::Style {
        border: Border {
            radius: 12.0.into(),
            ..style::card(t).border
        },
        ..style::card(t)
    })
    .into()
}

fn section_label(s: &str) -> Element<'_, Message> {
    text(s.to_uppercase()).size(12).font(style::BOLD).style(style::muted).into()
}

/// Today: your ROs, your flagged hours this pay period, and your ROs waiting on parts
fn today(app: &App) -> Element<'_, Message> {
    let loaded = app.ros_loaded_at.is_some();
    let ros = if loaded { app.my_ros.len().to_string() } else { "…".into() };
    let open = app.open.len();
    let ros_note = match open {
        0 => "None open in the Workbench yet".to_string(),
        1 => "1 open in the Workbench".to_string(),
        n => format!("{n} open in the Workbench"),
    };
    let report = app.hours.report(&Local, app.now * 1000, 0, xtime::ro::SPIFF_OVER);
    let day = |ms: i64| Local.timestamp_millis_opt(ms).earliest();
    let period = match (day(report.period.start), day(report.period.end - 1)) {
        (Some(a), Some(b)) => format!("{} {} – {}", a.format("%b"), a.day(), b.day()),
        _ => String::new(),
    };
    let waiting: Vec<&str> = app.my_ros.iter().filter(|r| r.waiting_parts).map(|r| r.ro.as_str()).collect();
    let waiting_note = match waiting.len() {
        _ if !loaded => "From Xtime".to_string(),
        0 => "Nothing waiting".to_string(),
        1..=3 => format!("RO {}", waiting.join(", ")),
        n => format!("RO {} and {} more", waiting[..2].join(", "), n - 2),
    };
    column![
        section_label("Today"),
        row![
            tile("ROs assigned to you", ros, ros_note),
            tile("Flagged this pay period", format!("{:.1} h", report.total), period),
            tile(
                "Waiting on parts",
                if loaded { waiting.len().to_string() } else { "…".into() },
                waiting_note
            ),
        ]
        .spacing(12)
    ]
    .spacing(10)
    .into()
}

/// The diagnostic software: one card each
fn software(w: &Welcome, dark: bool) -> Element<'_, Message> {
    let note = match &w.latest {
        Check::Checking => "Looking up the newest on Ford's download page…".to_string(),
        Check::Done(_) => "Checked just now".to_string(),
        Check::SignedOut => "Sign in to PTS to see Ford's newest".to_string(),
        Check::Failed(e) => format!("Couldn't check Ford's download page ({e})"),
    };
    let cards = w.programs().into_iter().map(|p| program(w, p, dark)).collect::<Vec<_>>();
    column![
        row![
            section_label("Diagnostic software"),
            horizontal_space(),
            text(note).size(12).style(style::muted)
        ]
        .align_y(Alignment::Center),
        iced::widget::Row::with_children(cards).spacing(12),
    ]
    .spacing(10)
    .into()
}

/// A status label: its icon (drawn: the app's font has no ✓ or ↑) and words, on one line whatever the room
fn badge<'a>(icon: Option<Icon>, label: &'a str, color: Color) -> Element<'a, Message> {
    let words = text(label).size(12).font(style::BOLD).wrapping(Wrapping::None);
    let inside: Element<'a, Message> = match icon {
        Some(icon) => row![Canvas::new(Mark { icon, color }).width(11).height(11), words]
            .spacing(5)
            .align_y(Alignment::Center)
            .into(),
        None => words.into(),
    };
    container(inside).padding([3, 10]).style(style::pill(color)).into()
}

fn program(w: &Welcome, p: Program, dark: bool) -> Element<'_, Message> {
    let status = w.status(p);
    let muted = |t: &Theme| style::colors(t).muted;
    let (mark, about) = (p.mark(), p.about());
    let head = row![
        container(text(mark).size(11).font(style::BOLD).style(|t: &Theme| text::Style {
            color: Some(style::colors(t).accent)
        }))
        .width(42)
        .height(42)
        .center_x(42)
        .center_y(42)
        .style(|t: &Theme| container::Style {
            background: Some(style::colors(t).sel.into()),
            border: Border {
                radius: 10.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        }),
        // (the name takes what room the label leaves: the label stays on one line)
        column![text(p.name()).size(16).font(style::BOLD), text(about).size(12).style(style::muted)]
            .spacing(1)
            .width(Length::Fill),
        match &status {
            Status::Checking => text("Checking…").size(12).style(style::muted).wrapping(Wrapping::None).into(),
            Status::UpToDate => badge(Some(Icon::Check), "Up to date", ok_color(dark)),
            Status::Update(_) => badge(Some(Icon::Up), "Update available", warn_color(dark)),
            Status::NotInstalled => badge(None, "Not installed", Color::from_rgb8(0x8a, 0x93, 0x9d)),
            Status::CantCheck => badge(None, "Couldn't check", Color::from_rgb8(0x8a, 0x93, 0x9d)),
        },
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let figure = |label: &'static str, value: Element<'static, Message>| -> Element<'static, Message> {
        column![text(label).size(12).style(style::muted), value].spacing(3).into()
    };
    let have: Element<'_, Message> = match w.installed_version(p) {
        Some(v) => text(v.to_string()).size(18).font(style::BOLD).into(),
        None if w.installed.is_none() => text("…").size(18).style(style::muted).into(),
        None => text("Not installed")
            .size(18)
            .style(move |t: &Theme| text::Style { color: Some(muted(t)) })
            .into(),
    };
    let newest: Element<'_, Message> = match (&status, w.latest(p)) {
        (Status::Update(r), _) => text(r.version.clone()).size(18).font(style::BOLD).color(warn_color(dark)).into(),
        (_, Some(r)) => text(r.version.clone()).size(18).font(style::BOLD).into(),
        _ if w.latest == Check::Checking => text("…").size(18).style(style::muted).into(),
        _ => text("—").size(18).style(style::muted).into(),
    };
    let mut card = column![
        head,
        row![figure("On this computer", have), figure("Newest from Ford", newest)].spacing(24)
    ]
    .spacing(14);
    match (&status, &w.latest) {
        (Status::Update(_), _) => {
            card = card.push(
                button(text("Open download page").size(13).font(style::BOLD))
                    .padding([8, 14])
                    .style(style::ghost)
                    .on_press(Message::WelcomeDownloads),
            )
        }
        (Status::CantCheck, Check::SignedOut) => {
            card = card.push(
                button(text("Sign in to PTS to check").size(13).font(style::BOLD))
                    .padding([8, 14])
                    .style(button::primary)
                    .on_press(Message::WelcomeSignIn),
            )
        }
        _ => {}
    }
    container(card)
        .padding(18)
        .width(Length::Fill)
        .style(|t: &Theme| container::Style {
            border: Border {
                radius: 12.0.into(),
                ..style::card(t).border
            },
            ..style::card(t)
        })
        .into()
}

/// The icons drawn in a status label
#[derive(Debug, Clone, Copy)]
enum Icon {
    Check,
    Up,
}

struct Mark {
    icon: Icon,
    color: Color,
}

impl canvas::Program<Message> for Mark {
    type State = ();

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let at = |x: f32, y: f32| Point::new(x * w, y * h);
        let path = match self.icon {
            Icon::Check => Path::new(|b| {
                b.move_to(at(0.12, 0.55));
                b.line_to(at(0.4, 0.82));
                b.line_to(at(0.9, 0.22));
            }),
            Icon::Up => Path::new(|b| {
                b.move_to(at(0.5, 0.9));
                b.line_to(at(0.5, 0.12));
                b.move_to(at(0.15, 0.45));
                b.line_to(at(0.5, 0.12));
                b.line_to(at(0.85, 0.45));
            }),
        };
        frame.stroke(
            &path,
            Stroke::default()
                .with_color(self.color)
                .with_width(2.0)
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round),
        );
        vec![frame.into_geometry()]
    }
}