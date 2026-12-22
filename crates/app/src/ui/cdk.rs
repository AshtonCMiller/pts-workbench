//! The CDK page: CDK Unify's own Electronic Time Clock, inside the app (crates/webpane). It's CDK's page as it is:
//! signing in to Unify and the Time Clock (employee ID, company, PIN) happen there, with your own login, and every
//! punch is CDK's own. It stays signed in between starts (the pages' own profile), like the Xtime and PTS pages.
//!
//! Record for review: the page's requests to CDK, while you clock in or out as usual, saved to a file to send in
//! (crates/webpane/src/capture.rs: PINs, passwords, sign-ins and cookies taken out first). Only while it's on, and
//! it stops by itself after a while (CDK_RECORD_FOR).

use iced::widget::{Space, button, column, horizontal_space, row, text};
use iced::{Alignment, Element};

use super::{pill, style};
use crate::app::{App, CDK_PANE, Message};

const RED: [u8; 3] = [214, 64, 64];
const GREEN: [u8; 3] = [52, 160, 92];

pub fn view(app: &App) -> Element<'_, Message> {
    let mut bar = row![text("CDK · Electronic Time Clock").size(13).font(style::BOLD)]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding([4, 10]);

    // what the recording's doing, in the middle
    bar = match (&app.cdk_recording, &app.cdk_recorded) {
        (Some((_, since)), _) => {
            let secs = since.elapsed().as_secs();
            bar.push(pill(format!("● Recording  {}:{:02}", secs / 60, secs % 60), RED)).push(
                text("Clock in or out as usual, then Stop.")
                    .size(12)
                    .style(style::muted),
            )
        }
        (None, Some(Ok((file, n)))) => {
            let name = file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            bar.push(pill(format!("Saved {n} request{}", if *n == 1 { "" } else { "s" }), GREEN))
                .push(text(name).size(12).style(style::muted))
                .push(
                    button(text("Show the file").size(12))
                        .padding([3, 10])
                        .style(style::ghost)
                        .on_press(Message::CdkShowRecording),
                )
        }
        (None, Some(Err(e))) => bar.push(text(format!("Couldn't record: {e}")).size(12).style(style::muted)),
        (None, None) => bar.push(text("CDK's own page: sign in and punch here, as in Unify").size(12).style(style::muted)),
    };

    let record = if app.cdk_recording.is_some() {
        button(text("Stop").size(12)).padding([3, 10]).style(style::toggle(true)).on_press(Message::CdkRecord(false))
    } else {
        button(text("Record for review").size(12))
            .padding([3, 10])
            .style(style::ghost)
            .on_press(Message::CdkRecord(true))
    };
    bar = bar
        .push(horizontal_space())
        .push(record)
        .push(Space::with_width(4))
        .push(
            button(text("Back to Time Clock").size(12))
                .padding([3, 10])
                .style(style::ghost)
                .on_press(Message::CdkTimeClock),
        )
        .push(
            button(text("Reload").size(12))
                .padding([3, 10])
                .style(style::ghost)
                .on_press(Message::ReloadPane),
        );
    column![bar, super::workbench::site_room(app, CDK_PANE.to_string())].into()
}