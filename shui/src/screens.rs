use std::time::Duration;

use retroflux_ui::{Color, Element, ListState, column, list, paragraph, row, spacer, text};

use crate::cli::{Buttons, Item};

const INK: Color = Color::rgb(30, 33, 31);
const PAPER: Color = Color::rgb(247, 249, 246);
const MUTED: Color = Color::rgb(156, 161, 157);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Confirm,
    Select(usize),
    Cancel,
    Menu,
    Timeout,
}

type View<'a> = Element<'a, Action>;

fn hints<'a>(buttons: &Buttons, focus: bool) -> View<'a> {
    let pill = |key, label: &str, action| {
        text(format!("{key}  {label}"), 20.)
            .bold()
            .padding_x(18.)
            .padding_y(8.)
            .background(INK)
            .pill()
            .on_click(action)
    };
    let mut children = vec![spacer()];
    if let Some(label) = &buttons.cancel {
        children.push(pill('B', label, Action::Cancel));
    }
    if let Some(label) = &buttons.confirm {
        children.push(
            pill('A', label, Action::Confirm)
                .focused(focus)
                .background(PAPER)
                .color(Color::BLACK),
        );
    }
    children.push(spacer());
    row(children).gap(12.)
}

fn centered<'a>(title: &'a str, subtext: Option<&'a str>, footer: Option<View<'a>>) -> View<'a> {
    let mut parts = vec![spacer(), text(title, 34.).bold().center_text()];
    if let Some(detail) = subtext {
        parts.push(paragraph(detail, 22., 2).center_text().color(MUTED));
    }
    parts.extend(footer);
    parts.push(spacer());
    column(parts)
        .padding_x(40.)
        .gap(16.)
        .color(PAPER)
        .background(Color::BLACK)
}

pub fn message<'a>(title: &'a str, subtext: Option<&'a str>, buttons: &Buttons) -> View<'a> {
    let footer =
        (buttons.confirm.is_some() || buttons.cancel.is_some()).then(|| hints(buttons, true));
    centered(title, subtext, footer)
}

fn offset(elapsed: Duration) -> f32 {
    let phase = (elapsed.as_millis() % 2000) as f32 / 1000.;
    300. * (1. - (phase - 1.).abs())
}

pub fn progress<'a>(title: &'a str, subtext: &'a str, elapsed: Duration) -> View<'a> {
    let fill = row([]).width(100.).height(10.).background(PAPER).pill();
    let track = row([row([]).width(offset(elapsed)), fill])
        .width(400.)
        .background(INK)
        .pill();
    centered(title, Some(subtext), Some(row([spacer(), track, spacer()])))
}

pub fn choices<'a>(
    title: &'a str,
    buttons: &Buttons,
    items: &'a [Item],
    state: &'a mut ListState,
) -> View<'a> {
    let rows = list(state, items.len(), 48., |i, selected| {
        let mut label = text(&items[i].label, 26.).padding_x(16.).padding_y(4.);
        if selected {
            label = label.color(Color::BLACK).background(PAPER).pill();
        }
        row([label]).on_click(Action::Select(i))
    });
    column([
        text(title, 30.).bold().center_text(),
        rows,
        hints(buttons, false),
    ])
    .padding(30.)
    .gap(14.)
    .color(PAPER)
    .background(Color::BLACK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use retroflux_ui::{Navigation, Viewport};

    #[test]
    fn layout_and_focus_at_brick_size() {
        let mut ui = crate::screen::ui();
        let viewport = Viewport::new(1024, 768, 480., 1.).unwrap();
        let buttons = Buttons {
            confirm: Some("OK".into()),
            cancel: Some("Cancel".into()),
        };
        let frame = ui.layout(
            viewport,
            message(
                "Update failed",
                Some("Keeping the previous version"),
                &buttons,
            ),
        );
        assert_eq!(frame.confirm(), Some(&Action::Confirm));
        let frame = ui.layout(
            viewport,
            progress("Installing", "Do not power off", Duration::ZERO),
        );
        assert_eq!(frame.confirm(), None);
        assert_eq!(
            [0, 500, 1000, 1500, 2000].map(|ms| offset(Duration::from_millis(ms))),
            [0., 150., 300., 150., 0.]
        );
        let items = (0..20)
            .map(|i| Item {
                value: i.to_string(),
                label: format!("Item {i}"),
            })
            .collect::<Vec<_>>();
        let mut state = ListState::default();
        let frame = ui.layout(viewport, choices("Boot", &buttons, &items, &mut state));
        assert_eq!(frame.confirm(), Some(&Action::Select(0)));
        state.navigate_wrapping(Navigation::Up);
        let frame = ui.layout(viewport, choices("Boot", &buttons, &items, &mut state));
        assert_eq!(frame.confirm(), Some(&Action::Select(19)));
    }
}
