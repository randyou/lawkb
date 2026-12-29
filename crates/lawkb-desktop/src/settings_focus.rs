//! Reveal the first frame of a new settings focus, without changing layout or tab order.
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, ScrollHandle, WeakFocusHandle, Window, point, px,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct FocusRevealTracker(Rc<RefCell<Option<WeakFocusHandle>>>);

impl FocusRevealTracker {
    pub(crate) fn scope(&self, scroll: Option<ScrollHandle>) -> FocusRevealScope {
        FocusRevealScope {
            tracker: self.clone(),
            scroll,
        }
    }

    pub(crate) fn observe(&self, window: &Window, cx: &App) {
        *self.0.borrow_mut() = window.focused(cx).map(|focus| focus.downgrade());
    }

    pub(crate) fn clear(&self) {
        *self.0.borrow_mut() = None;
    }

    fn begin(&self, focus: &WeakFocusHandle) -> bool {
        let mut last = self.0.borrow_mut();
        if last.as_ref() == Some(focus) {
            return false;
        }
        *last = Some(focus.clone());
        true
    }
}

pub(crate) struct FocusRevealScope {
    tracker: FocusRevealTracker,
    scroll: Option<ScrollHandle>,
}

impl FocusRevealScope {
    /// Delegate the exact child's layout, role, accessibility and paint. This
    /// adds no div, layout constraints, focus stop, or accessibility node.
    pub(crate) fn target(&self, child: impl IntoElement) -> AnyElement {
        let child = child.into_any_element();
        if let Some(scroll) = &self.scroll {
            RevealTarget {
                child,
                tracker: self.tracker.clone(),
                scroll: scroll.clone(),
            }
            .into_any_element()
        } else {
            child
        }
    }
}

pub(crate) trait RevealTargetExt: IntoElement {
    fn reveal_in(self, scope: &FocusRevealScope) -> AnyElement {
        scope.target(self)
    }
}

impl<T: IntoElement> RevealTargetExt for T {}

struct RevealTarget {
    child: AnyElement,
    tracker: FocusRevealTracker,
    scroll: ScrollHandle,
}

fn reveal_delta(viewport: Bounds<Pixels>, target: Bounds<Pixels>) -> Pixels {
    if viewport.size.height <= px(0.) {
        return px(0.);
    }
    let margin = px(6_f32.min(viewport.size.height.as_f32() / 10.));
    let top = viewport.top() + margin;
    let bottom = viewport.bottom() - margin;
    if target.size.height > bottom - top || target.top() < top {
        top - target.top()
    } else if target.bottom() > bottom {
        bottom - target.bottom()
    } else {
        px(0.)
    }
}

impl Element for RevealTarget {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // The public prepaint API returns the actual focused descendant, not a
        // guessed tab index or debug/accessibility-tree-only geometry.
        let Some(focus) = self.child.prepaint(window, cx) else {
            return;
        };
        let focus = focus.downgrade();
        if !self.tracker.begin(&focus) {
            return;
        }
        let viewport = self.scroll.bounds();
        let dy = reveal_delta(viewport, bounds);
        let previous = self.scroll.offset();
        let next_y = px((previous.y + dy)
            .as_f32()
            .clamp(-self.scroll.max_offset().y.as_f32(), 0.));
        if dy == px(0.) || next_y == previous.y {
            return;
        }
        let scroll = self.scroll.clone();
        let tracker = self.tracker.clone();
        // Apply one minimal correction after layout. Neither a later focus
        // action nor a wheel/pointer scroll may be overwritten by stale work.
        window.on_next_frame(move |window, _| {
            if tracker.0.borrow().as_ref() == Some(&focus)
                && focus
                    .upgrade()
                    .is_some_and(|handle| handle.is_focused(window) && handle.is_rendered(window))
                && scroll.offset() == previous
                && scroll.bounds() == viewport
            {
                scroll.set_offset(point(previous.x, next_y));
                window.refresh();
            }
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    fn rect(y: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(y)), size(px(100.), px(h)))
    }

    #[test]
    fn focus_reveal_uses_minimum_vertical_scroll_and_leaves_visible_targets_alone() {
        let viewport = rect(100., 300.);
        assert_eq!(reveal_delta(viewport, rect(180., 48.)), px(0.));
        assert_eq!(reveal_delta(viewport, rect(405., 48.)), px(-59.));
        assert_eq!(reveal_delta(viewport, rect(80., 48.)), px(26.));
        assert_eq!(reveal_delta(viewport, rect(160., 400.)), px(-54.));
        assert_eq!(reveal_delta(rect(0., 0.), rect(50., 20.)), px(0.));
    }
}
