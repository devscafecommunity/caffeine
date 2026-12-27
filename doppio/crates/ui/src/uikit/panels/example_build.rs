//! The card over the editor while an example project is being built.

use crate::uikit::components::{button, progress};
use crate::uikit::id;
use crate::uikit::theme;
use iced::widget::{column, container, row, space, text};
use iced::{Element, Length};

pub fn view<'a, Message: Clone + 'a>(
    title: String,
    line: String,
    fraction: f32,
    failed: bool,
    on_stop: Message,
) -> Element<'a, Message> {
    let color = if failed {
        theme::DANGER
    } else {
        theme::TEXT_MUTED
    };
    container(
        column![
            row![
                text(title).size(13).color(theme::TEXT),
                space::horizontal(),
                button::compact(
                    id::EXAMPLE_BUILD_STOP,
                    if failed { "Close" } else { "Stop" },
                    on_stop,
                ),
            ]
            .align_y(iced::Alignment::Center),
            text(line).size(11).color(color),
            progress::bar(id::EXAMPLE_BUILD_PROGRESS, fraction),
        ]
        .spacing(6),
    )
    .width(Length::Fixed(460.0))
    .padding(12)
    .style(theme::menu)
    .into()
}
