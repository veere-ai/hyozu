use super::*;
use iced::widget::column;

impl App {
    pub(super) fn detail(&self, id: ChartId) -> Element<'_, Message> {
        let v = &self.variants[id.0];
        let back: Element<'_, Message> = control(text("←  Gallery")).style(ghost).on_press(Message::Back).boxed();
        let preview = control(text("Preview")).on_press(Message::Source(false));
        let preview: Element<'_, Message> = if self.source {
            preview.style(ghost).boxed()
        } else {
            preview.style(outline).boxed()
        };
        let code = control(text("Source")).on_press(Message::Source(true));
        let code: Element<'_, Message> = if self.source {
            code.style(outline).boxed()
        } else {
            code.style(ghost).boxed()
        };
        let mut actions = row![back, spring(), preview, code]
            .spacing(7)
            .align_y(Alignment::Center);
        if matches!(v.build, charts::Builder::Orbital(_)) && !self.source {
            actions = actions
                .push(control(text("↶")).style(outline).on_press(Message::Orbit(-20.)).boxed())
                .push(control(text("↷")).style(outline).on_press(Message::Orbit(20.)).boxed());
        }
        if self.source {
            actions = actions.push(
                control(text(if self.copied { "Copied" } else { "Copy code" }))
                    .style(outline)
                    .on_press(Message::Copy)
                    .boxed(),
            );
        }
        let content: Element<'_, Message> = if self.source {
            let code = text_editor(&self.code)
                .on_action(Message::Code)
                .highlight("rs")
                .font(Font::MONOSPACE)
                .size(13);
            scrollable(code).height(Fill).boxed()
        } else {
            self.preview(id, true, Fill)
        };
        let surface: Element<'_, Message> = ui::card(content).width(Fill).height(Fill).padding(8).boxed();
        column![
            actions,
            heading(v.name, 30),
            text(v.category.label()).size(14).style(ui::muted),
            surface
        ]
        .spacing(12)
        .padding(if self.width < 760. { 16 } else { 26 })
        .width(Fill)
        .height(Fill)
        .boxed()
    }
}
