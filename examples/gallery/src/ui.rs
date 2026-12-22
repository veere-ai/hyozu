//! The gallery's few themed widgets, built from iced's own.
use iced::widget::{Button, Container, button, container, rule, text};
use iced::{Border, Color, Element, Theme, Widget};

/// A compact button for toolbars.
pub fn control<'a, Message, W>(content: W) -> Button<'a, Message, W> {
    button(content).padding([6, 12])
}

/// A button that shows its surface only under the pointer.
pub fn ghost(theme: &Theme, status: button::Status) -> button::Style {
    let highlighted = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: highlighted.then(|| theme.palette().background.weak.color.into()),
        text_color: theme.palette().background.base.text,
        border: Border::default().rounded(6),
        ..Default::default()
    }
}

/// A [`ghost`] button with a visible edge.
pub fn outline(theme: &Theme, status: button::Status) -> button::Style {
    let style = ghost(theme, status);
    button::Style {
        border: style.border.width(1).color(theme.palette().background.strong.color),
        ..style
    }
}

/// A bordered surface for one piece of content.
pub fn card<'a, W>(content: W) -> Container<'a, W> {
    container(content).style(|theme: &Theme| container::Style {
        background: Some(theme.palette().background.weakest.color.into()),
        text_color: Some(theme.palette().background.base.text),
        border: Border::default()
            .rounded(10)
            .width(1)
            .color(theme.palette().background.weak.color),
        ..Default::default()
    })
}

/// A hairline between two rows.
pub fn separator<'a, Message: 'a>() -> Element<'a, Message> {
    rule::horizontal(1).style(rule::weak).boxed()
}

/// A hairline between two columns.
pub fn vertical_separator<'a, Message: 'a>() -> Element<'a, Message> {
    rule::vertical(1).style(rule::weak).boxed()
}

/// Text that recedes behind the main text.
pub fn muted(theme: &Theme) -> text::Style {
    let color = theme.palette().background.base.text;
    text::Style {
        color: Some(Color {
            a: color.a * 0.65,
            ..color
        }),
        ..Default::default()
    }
}
