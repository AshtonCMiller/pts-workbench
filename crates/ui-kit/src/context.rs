//! A right-click menu: right-click something and a small menu pops up where the mouse is (the Workshop Manual's
//! contents: "Open in new tab"). It unrolls with the app's little bounce, and goes once something in it is picked, on
//! a click anywhere else, or with Esc.
//!
//! `context_menu(row, menu)`: the row works as before (its own clicks); the menu is any element (usually a column of
//! [`item`]s).

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay};
use iced::event::{self, Event};
use iced::keyboard;
use iced::widget::{button, container, text};
use iced::{Element, Length, Point, Rectangle, Renderer, Size, Theme, Vector, window};

use crate::anim::{ease_out, ease_out_back};
use crate::style;

/// How long it takes to unroll
const OPEN: Duration = Duration::from_millis(200);

pub struct ContextMenu<'a, Message> {
    content: Element<'a, Message>,
    menu: Element<'a, Message>,
}

/// `content` with `menu` popping up where it's right-clicked
pub fn context_menu<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    menu: impl Into<Element<'a, Message>>,
) -> ContextMenu<'a, Message> {
    ContextMenu {
        content: content.into(),
        menu: menu.into(),
    }
}

/// The menu's card: its items in a column, with the app's floating look
pub fn card<'a, Message: 'a>(items: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(items).padding(4).width(220).style(style::floating_card).into()
}

/// One of the menu's items
pub fn item<'a, Message: Clone + 'a>(label: &'a str, on_press: Message) -> Element<'a, Message> {
    button(text(label).size(13))
        .padding([6, 10])
        .width(Length::Fill)
        .style(style::ghost)
        .on_press(on_press)
        .into()
}

#[derive(Default)]
struct State {
    open: bool,
    /// Where it was right-clicked, from the content's top left
    at: Vector,
    /// When it opened (for unrolling)
    since: Option<Instant>,
}

impl<Message> Widget<Message, Theme, Renderer> for ContextMenu<'_, Message> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content), Tree::new(&self.menu)]
    }

    fn diff(&self, tree: &mut Tree) {
        if tree.children.len() == 2 {
            tree.children[0].diff(self.content.as_widget());
            tree.children[1].diff(self.menu.as_widget());
        } else {
            tree.children = self.children();
        }
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(child) = layout.children().next() {
            self.content
                .as_widget()
                .draw(&tree.children[0], renderer, theme, style, child, cursor, viewport);
        }
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let bounds = layout.bounds();
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event {
            if let Some(p) = cursor.position_over(bounds) {
                let state = tree.state.downcast_mut::<State>();
                state.open = true;
                state.at = p - bounds.position();
                state.since = Some(Instant::now());
                shell.request_redraw(window::RedrawRequest::NextFrame);
                return event::Status::Captured;
            }
        }
        let Some(child) = layout.children().next() else {
            return event::Status::Ignored;
        };
        self.content
            .as_widget_mut()
            .on_event(&mut tree.children[0], event, child, cursor, renderer, clipboard, shell, viewport)
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        layout
            .children()
            .next()
            .map(|child| {
                self.content
                    .as_widget()
                    .mouse_interaction(&tree.children[0], child, cursor, viewport, renderer)
            })
            .unwrap_or_default()
    }

    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        if let Some(child) = layout.children().next() {
            self.content.as_widget().operate(&mut tree.children[0], child, renderer, operation);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let Tree { state, children, .. } = tree;
        let state = state.downcast_mut::<State>();
        if !state.open {
            // (the content's own overlays, when there are any)
            let child = layout.children().next()?;
            return self.content.as_widget_mut().overlay(&mut children[0], child, renderer, translation);
        }
        let at = layout.bounds().position() + translation + state.at;
        Some(overlay::Element::new(Box::new(MenuOverlay {
            menu: &mut self.menu,
            tree: &mut children[1],
            state,
            at,
        })))
    }
}

impl<'a, Message: 'a> From<ContextMenu<'a, Message>> for Element<'a, Message> {
    fn from(m: ContextMenu<'a, Message>) -> Self {
        Element::new(m)
    }
}

struct MenuOverlay<'a, 'b, Message> {
    menu: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    state: &'b mut State,
    /// Where it was right-clicked, in the window
    at: Point,
}

impl<Message> MenuOverlay<'_, '_, Message> {
    fn close(&mut self, shell: &mut Shell<'_, Message>) {
        self.state.open = false;
        shell.invalidate_layout();
        shell.request_redraw(window::RedrawRequest::NextFrame);
    }
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for MenuOverlay<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, bounds);
        let node = self.menu.as_widget().layout(self.tree, renderer, &limits);
        let size = node.size();
        // at the mouse, kept inside the window (above it when there's no room below)
        let x = self.at.x.min((bounds.width - size.width).max(0.0));
        let y = if self.at.y + size.height > bounds.height {
            (self.at.y - size.height).max(0.0)
        } else {
            self.at.y
        };
        node.move_to(Point::new(x, y))
    }

    fn draw(&self, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor) {
        let bounds = layout.bounds();
        let t = self
            .state
            .since
            .map(|s| (s.elapsed().as_secs_f32() / OPEN.as_secs_f32()).clamp(0.0, 1.0))
            .unwrap_or(1.0);
        // unrolling: the clip grows downwards while the menu settles into place (a touch past, then back)
        let clip = Rectangle {
            height: bounds.height * ease_out(t) + 12.0,
            x: bounds.x - 24.0,
            y: bounds.y - 12.0,
            width: bounds.width + 48.0,
        };
        let drop = (1.0 - ease_out_back(t)) * -6.0;
        renderer.with_layer(clip, |r| {
            r.with_translation(Vector::new(0.0, drop), |r| {
                self.menu.as_widget().draw(&*self.tree, r, theme, style, layout, cursor, &bounds);
            });
        });
    }

    fn on_event(
        &mut self,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) -> event::Status {
        let bounds = layout.bounds();
        let over = cursor.is_over(bounds);
        match &event {
            // still unrolling: the next frame
            Event::Window(window::Event::RedrawRequested(_)) => {
                if self.state.since.is_some_and(|s| s.elapsed() < OPEN) {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                }
            }
            // a click anywhere else, or Esc: it goes (the click still does what it does there)
            Event::Mouse(mouse::Event::ButtonPressed(_)) if !over => {
                self.close(shell);
                return event::Status::Ignored;
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => {
                self.close(shell);
                return event::Status::Captured;
            }
            _ => {}
        }
        let picked = over && matches!(event, Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)));
        let status = self
            .menu
            .as_widget_mut()
            .on_event(self.tree, event, layout, cursor, renderer, clipboard, shell, &bounds);
        // something in it picked: it goes
        if picked {
            self.close(shell);
        }
        status
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.menu
            .as_widget()
            .mouse_interaction(&*self.tree, layout, cursor, viewport, renderer)
    }

    fn is_over(&self, layout: Layout<'_>, _renderer: &Renderer, cursor_position: Point) -> bool {
        layout.bounds().contains(cursor_position)
    }
}