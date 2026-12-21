//! A non-Ford vehicle's ProDemand tab (crate::prodemand): which ProDemand vehicle it is (asked when the RO can't
//! tell), then Fluids, Specs and Labor under tabs whose highlight slides. A labor operation opens over the tab.

use iced::widget::{Column, Row, button, column, container, horizontal_space, row, stack, text, text_input};
use iced::{Alignment, Element, Length};
use prodemand::{Heading, LaborTime, STEPS, Table, choice_label};
use ui_kit::scroll::scrollable;

use super::{anim, style};
use crate::app::Message;
use crate::prodemand::{Load, Pick, PdMsg, PdView, Section, fitting};
use crate::workspace::Workspace;

fn card<'a>(content: impl Into<Element<'a, PdMsg>>) -> Element<'a, PdMsg> {
    container(content).padding(16).width(Length::Fill).style(style::card).into()
}

fn ghost<'a>(label: &'a str, msg: PdMsg) -> Element<'a, PdMsg> {
    button(text(label).size(13)).padding([5, 12]).style(style::ghost).on_press(msg).into()
}

fn waiting<'a>(say: &'a str) -> Element<'a, PdMsg> {
    card(text(say).style(style::muted))
}

pub fn view<'a>(ws: &'a Workspace) -> Element<'a, Message> {
    let ro = ws.ro.ro.clone();
    tab(&ws.pd, ws).map(move |m| Message::Pd(ro.clone(), m))
}

fn tab<'a>(pd: &'a PdView, ws: &'a Workspace) -> Element<'a, PdMsg> {
    let title = match pd.vehicle() {
        Some(v) => v.label(),
        None => ws.vehicle(),
    };
    let mut head = row![
        column![
            text("ProDemand").size(20).font(style::BOLD),
            text(title).size(13).style(style::muted),
        ]
        .spacing(2),
        horizontal_space(),
    ]
    .align_y(Alignment::Center)
    .spacing(8);
    if pd.vehicle().is_some() {
        head = head.push(ghost("Not this vehicle?", PdMsg::Again));
    }
    let body: Element<'a, PdMsg> = match &pd.pick {
        Pick::NotYet | Pick::Picking => waiting("Finding this vehicle in ProDemand…"),
        Pick::SignedOut => card(
            column![
                text("Sign in to ProDemand to see this vehicle's fluids, specs and labor times.").style(style::muted),
                button(text("Sign in to ProDemand")).padding([7, 16]).style(button::primary).on_press(PdMsg::SignIn),
            ]
            .spacing(10),
        ),
        Pick::Failed(e) => card(
            column![
                text(format!("Couldn't find this vehicle in ProDemand ({e})")).style(style::muted),
                button(text("Try again")).padding([7, 16]).style(button::primary).on_press(PdMsg::Start),
            ]
            .spacing(10),
        ),
        Pick::Ask { step, choices, vehicle } => {
            let so_far = vehicle.label();
            let mut chips = Row::new().spacing(8);
            for c in choices {
                chips = chips.push(
                    button(text(choice_label(*step, c)).size(14))
                        .padding([8, 14])
                        .style(style::toggle(false))
                        .on_press(PdMsg::Choose(c.clone())),
                );
            }
            card(
                column![
                    text(format!("Which {}?", STEPS[*step].1.to_lowercase())).size(16).font(style::BOLD),
                    text(if so_far.is_empty() {
                        "The RO doesn't say, so ProDemand needs to know. This is asked once for this vehicle.".to_string()
                    } else {
                        format!("{so_far}: the RO doesn't say. This is asked once for this vehicle.")
                    })
                    .size(13)
                    .style(style::muted),
                    chips.wrap(),
                ]
                .spacing(10),
            )
        }
        Pick::Ready(_) => ready(pd),
    };
    let page = column![head, body].spacing(14).padding(16).height(Length::Fill);
    match &pd.detail {
        Some(d) => stack![page, anim::modal(detail(d), d.phase, PdMsg::CloseDetail)].into(),
        None => page.into(),
    }
}

fn ready<'a>(pd: &'a PdView) -> Element<'a, PdMsg> {
    let tabs = anim::tabs(
        Section::ALL.iter().position(|s| *s == pd.section).unwrap_or(0),
        Section::ALL
            .iter()
            .map(|&s| {
                button(text(s.label()))
                    .padding([6, 14])
                    .style(style::tab(pd.section == s))
                    .on_press(PdMsg::Section(s))
                    .into()
            })
            .collect(),
    );
    let content: Element<'a, PdMsg> = match pd.section {
        Section::Fluids => fluids(pd),
        Section::Specs => specs(pd),
        Section::Labor => labor(pd),
    };
    column![tabs, content].spacing(12).height(Length::Fill).into()
}

fn failed_card<'a>(what: &str, e: &str, again: PdMsg) -> Element<'a, PdMsg> {
    card(
        row![
            text(format!("Couldn't read {what} ({e})")).style(style::muted).width(Length::Fill),
            button(text("Try again").size(13)).padding([5, 12]).style(button::primary).on_press(again),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
}

// ---------- Fluids ----------

fn fluids<'a>(pd: &'a PdView) -> Element<'a, PdMsg> {
    let list = match &pd.fluids {
        Load::NotRead | Load::Reading => return waiting("Reading the fluid capacities…"),
        Load::Failed(e) => return failed_card("the fluid capacities", e, PdMsg::Section(Section::Fluids)),
        Load::Ready(l) => l,
    };
    let mut col = Column::new().spacing(8);
    for f in list {
        let amount = [f.standard.as_str(), f.metric.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let mut left = column![text(f.kind.clone()).size(15).font(style::BOLD)].spacing(3);
        if !f.application.is_empty() {
            left = left.push(text(f.application.clone()).size(12).style(style::muted));
        }
        if !f.spec.is_empty() {
            left = left.push(text(f.spec.clone()).size(13));
        }
        if !f.note.is_empty() {
            left = left.push(text(f.note.clone()).size(12).style(style::muted));
        }
        col = col.push(card(
            row![
                left.width(Length::Fill),
                text(if amount.is_empty() { "—".into() } else { amount }).size(16).font(style::BOLD),
            ]
            .spacing(14)
            .align_y(Alignment::Start),
        ));
    }
    if list.is_empty() {
        col = col.push(text("ProDemand has no fluid capacities for this vehicle.").style(style::muted));
    }
    scrollable(col).height(Length::Fill).main().into()
}

// ---------- Specs ----------

fn specs<'a>(pd: &'a PdView) -> Element<'a, PdMsg> {
    let list = match &pd.specs {
        Load::NotRead | Load::Reading => return waiting("Reading the common specs…"),
        Load::Failed(e) => return failed_card("the common specs", e, PdMsg::Section(Section::Specs)),
        Load::Ready(l) => l,
    };
    let Some(v) = pd.vehicle() else { return waiting("…") };
    let mut col = Column::new().spacing(4);
    for h in fitting(list, v) {
        col = col.push(spec_heading(pd, h, 0));
    }
    if list.is_empty() {
        col = col.push(text("ProDemand has no common specs for this vehicle.").style(style::muted));
    }
    scrollable(col).height(Length::Fill).main().into()
}

fn spec_heading<'a>(pd: &'a PdView, h: &'a Heading, depth: u16) -> Element<'a, PdMsg> {
    let open = pd.open_specs.contains(&h.id);
    let arrow = if open { "▾" } else { "▸" };
    let label = row![
        style::symbol(arrow).size(13).width(14),
        text(tidy(&h.title)).size(14).font(if depth == 0 { style::BOLD } else { iced::Font::DEFAULT }),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let mut col = column![
        button(label)
            .width(Length::Fill)
            .padding(iced::Padding {
                top: 7.0,
                bottom: 7.0,
                left: 10.0 + f32::from(depth) * 18.0,
                right: 10.0,
            })
            .style(style::list_item(open))
            .on_press(PdMsg::ToggleSpec(h.id.clone()))
    ]
    .spacing(4);
    if open {
        let Some(v) = pd.vehicle() else { return col.into() };
        if h.items.is_empty() {
            let body: Element<'a, PdMsg> = match pd.spec_tables.get(&h.id) {
                Some(Load::Ready(t)) if !t.is_empty() => column(t.iter().map(table)).spacing(10).into(),
                Some(Load::Ready(_)) => text("Nothing to show here.").size(13).style(style::muted).into(),
                Some(Load::Failed(e)) => text(format!("Couldn't read it ({e})")).size(13).style(style::muted).into(),
                _ => text("Reading…").size(13).style(style::muted).into(),
            };
            col = col.push(
                container(body)
                    .padding(iced::Padding {
                        top: 4.0,
                        bottom: 8.0,
                        left: 28.0 + f32::from(depth) * 18.0,
                        right: 8.0,
                    })
                    .width(Length::Fill),
            );
        } else {
            for c in fitting(&h.items, v) {
                col = col.push(spec_heading(pd, c, depth + 1));
            }
        }
    }
    col.into()
}

/// "ENGINE COOLING (2.5L)" → "Engine Cooling (2.5L)"; titles already in mixed case stay as they are
fn tidy(t: &str) -> String {
    if t.chars().any(|c| c.is_ascii_lowercase()) {
        return t.to_string();
    }
    t.split(' ')
        .map(|w| {
            // (sizes, codes and short words like A/C stay)
            if w.chars().any(|c| c.is_ascii_digit()) || w.len() <= 3 && w.contains('/') || w == "&" {
                return w.to_string();
            }
            let mut cs = w.chars();
            match cs.next() {
                Some(f) => f.to_string() + &cs.as_str().to_ascii_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A spec table: its title, then its rows (the first in bold when it names the columns)
fn table<'a>(t: &'a Table) -> Element<'a, PdMsg> {
    let mut col = Column::new().spacing(2);
    if !t.title.is_empty() {
        col = col.push(text(t.title.clone()).size(13).font(style::BOLD).style(style::muted));
    }
    let header = t.rows.first().is_some_and(|r| r.len() > 1 && r.iter().all(|c| !c.chars().any(|ch| ch.is_ascii_digit())));
    for (i, r) in t.rows.iter().enumerate() {
        let bold = header && i == 0;
        let mut line = Row::new().spacing(12);
        for (j, c) in r.iter().enumerate() {
            let cell = text(c.clone()).size(13);
            let cell = if bold { cell.font(style::BOLD).style(style::muted) } else { cell };
            line = line.push(container(cell).width(if j == 0 { Length::FillPortion(3) } else { Length::FillPortion(2) }));
        }
        col = col.push(container(line).padding([5, 10]).width(Length::Fill).style(if i % 2 == 1 { style::panel } else { plain }));
    }
    container(col).width(Length::Fill).into()
}

fn plain(_: &iced::Theme) -> container::Style {
    container::Style::default()
}


// ---------- Labor ----------

fn labor<'a>(pd: &'a PdView) -> Element<'a, PdMsg> {
    let mut bar = row![
        text_input("Search labor: water pump, brake pads, spark plugs…", &pd.labor_query)
            .on_input(PdMsg::LaborQuery)
            .on_submit(PdMsg::LaborSearch)
            .padding([8, 12])
            .width(Length::Fill),
        button(text("Search").size(13).font(style::BOLD))
            .padding([8, 16])
            .style(button::primary)
            .on_press_maybe((pd.labor_query.trim().len() >= 2).then_some(PdMsg::LaborSearch)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if !pd.labor_for.is_empty() {
        bar = bar.push(ghost("Every operation", PdMsg::LaborAll));
    }
    let list: Element<'a, PdMsg> = match &pd.labor {
        Load::NotRead | Load::Reading => waiting("Reading labor…"),
        Load::Failed(e) => failed_card("labor", e, PdMsg::LaborAll),
        Load::Ready(groups) => {
            let mut col = Column::new().spacing(4);
            for g in groups {
                col = col.push(text(g.name.clone()).size(13).font(style::BOLD).style(style::muted));
                for s in &g.subgroups {
                    let key = (g.name.clone(), s.name.clone());
                    let open = pd.open_subs.contains(&key);
                    col = col.push(
                        button(
                            row![style::symbol(if open { "▾" } else { "▸" }).size(13).width(14), text(s.name.clone()).size(14)]
                                .spacing(6)
                                .align_y(Alignment::Center),
                        )
                        .width(Length::Fill)
                        .padding([7, 10])
                        .style(style::list_item(open))
                        .on_press(PdMsg::ToggleSub(key.clone())),
                    );
                    if open {
                        let ops: Vec<prodemand::Operation> = if pd.labor_for.is_empty() {
                            match pd.ops.get(&key) {
                                Some(Load::Ready(o)) => o.clone(),
                                Some(Load::Failed(e)) => {
                                    col = col.push(text(format!("Couldn't read it ({e})")).size(13).style(style::muted));
                                    continue;
                                }
                                _ => {
                                    col = col.push(
                                        container(text("Reading…").size(13).style(style::muted)).padding([2, 34]),
                                    );
                                    continue;
                                }
                            }
                        } else {
                            s.operations.clone()
                        };
                        for op in ops {
                            let label = row![
                                text(op.component.clone()).size(13).width(Length::Fill),
                                text(op.operation.clone()).size(12).style(style::muted),
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center);
                            col = col.push(
                                button(label)
                                    .width(Length::Fill)
                                    .padding(iced::Padding {
                                        top: 6.0,
                                        bottom: 6.0,
                                        left: 34.0,
                                        right: 10.0,
                                    })
                                    .style(style::list_item(false))
                                    .on_press(PdMsg::OpenOp(key.clone(), op.clone())),
                            );
                        }
                    }
                }
            }
            if groups.is_empty() {
                col = col.push(text("Nothing matches that.").style(style::muted));
            }
            scrollable(col).height(Length::Fill).main().into()
        }
    };
    column![bar, list].spacing(10).height(Length::Fill).into()
}

fn times<'a>(list: &'a [LaborTime]) -> Element<'a, PdMsg> {
    let mut col = Column::new().spacing(2);
    for (i, t) in list.iter().enumerate() {
        let mut left = column![text(t.applies.clone()).size(13)].spacing(1);
        if !t.note.is_empty() {
            left = left.push(text(t.note.clone()).size(12).style(style::muted));
        }
        let mut hours = row![text(format!("{} h", t.hours)).size(14).font(style::BOLD)].spacing(6);
        if !t.warranty.is_empty() {
            hours = hours.push(text(format!("warr {} h", t.warranty)).size(12).style(style::muted));
        }
        col = col.push(
            container(row![left.width(Length::Fill), hours].spacing(10).align_y(Alignment::Center))
                .padding([6, 10])
                .width(Length::Fill)
                .style(if i % 2 == 0 { style::panel } else { plain }),
        );
    }
    col.into()
}

fn detail<'a>(d: &'a crate::prodemand::Detail) -> Element<'a, PdMsg> {
    let head = row![
        column![
            text(d.op.component.clone()).size(18).font(style::BOLD),
            text(format!("{} · {} › {}", d.op.operation, d.sub.0, d.sub.1)).size(12).style(style::muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        button(style::symbol("✕").size(14)).padding([4, 10]).style(style::ghost).on_press(PdMsg::CloseDetail),
    ]
    .align_y(Alignment::Start);
    let body: Element<'a, PdMsg> = match &d.load {
        Load::NotRead | Load::Reading => text("Reading the labor times…").style(style::muted).into(),
        Load::Failed(e) => text(format!("Couldn't read the labor times ({e})")).style(style::muted).into(),
        Load::Ready(x) => {
            let mut col = Column::new().spacing(10);
            if !x.note.is_empty() {
                col = col.push(text(x.note.clone()).size(13).style(style::muted));
            }
            col = col.push(times(&x.times));
            if !x.combinations.is_empty() {
                col = col.push(text("Done with it").size(13).font(style::BOLD));
                for (component, op, t) in &x.combinations {
                    col = col.push(
                        column![
                            text(format!("{component} · {op}")).size(13).font(style::BOLD),
                            times(t),
                        ]
                        .spacing(4),
                    );
                }
            }
            scrollable(col).height(Length::Shrink).into()
        }
    };
    container(column![head, body].spacing(12))
        .padding(18)
        .width(560)
        .max_height(620)
        .style(style::floating_card)
        .into()
}