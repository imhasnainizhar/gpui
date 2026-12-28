//! Div is the central, reusable element that most GPUI trees will be built from.
//! It functions as a container for other elements, and provides a number of
//! useful features for laying out and styling its children as well as binding
//! mouse events and action handlers. It is meant to be similar to the HTML `<div>`
//! element, but for GPUI.
//!
//! # Build your own div
//!
//! GPUI does not directly provide APIs for stateful, multi step events like `click`
//! and `drag`. We want GPUI users to be able to build their own abstractions for
//! their own needs. However, as a UI framework, we're also obliged to provide some
//! building blocks to make the process of building your own elements easier.
//! For this we have the [`Interactivity`] and the [`StyleRefinement`] structs, as well
//! as several associated traits. Together, these provide the full suite of Dom-like events
//! and Tailwind-like styling that you can use to build your own custom elements. Div is
//! constructed by combining these two systems into an all-in-one element.

use crate::{
    AnyElement, App, Bounds, Display, Element, ElementId, GlobalElementId, Hitbox,
    ImageCacheProvider, InspectorElementId, InteractiveElement, Interactivity, LayoutId, Overflow,
    ParentElement, Pixels, Point, StyleRefinement, Styled, Window,
    element::{ElementBox, element_box},
    point,
};
use smallvec::SmallVec;

#[cfg(feature = "stacker")]
type StackSafe<T> = stacksafe::StackSafe<T>;
#[cfg(not(feature = "stacker"))]
type StackSafe<T> = T;

/// Construct a new [`Div`] element
#[track_caller]
pub fn div() -> Div {
    Div {
        interactivity: Interactivity::boxed(),
        children: SmallVec::default(),
        prepaint_listener: None,
        image_cache: None,
        prepaint_order_fn: None,
    }
}

type PrepaintListener = dyn Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App);
type PrepaintOrder = dyn Fn(&mut Window, &mut App) -> SmallVec<[usize; 8]>;

/// A [`Div`] element, the all-in-one element for building complex UIs in GPUI
pub struct Div {
    // Kept out of line because builder methods move the `Div` by value on every call,
    // and `Interactivity` is over a kilobyte.
    interactivity: ElementBox<Interactivity>,
    children: SmallVec<[StackSafe<AnyElement>; 2]>,
    prepaint_listener: Option<ElementBox<PrepaintListener>>,
    image_cache: Option<ElementBox<dyn ImageCacheProvider>>,
    prepaint_order_fn: Option<ElementBox<PrepaintOrder>>,
}

impl Div {
    /// Add a listener to be called when the children of this `Div` are prepainted.
    /// This allows you to store the [`Bounds`] of the children for later use.
    pub fn on_children_prepainted(
        mut self,
        listener: impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.prepaint_listener = Some(element_box!(listener, PrepaintListener));
        self
    }

    /// Add an image cache at the location of this div in the element tree.
    pub fn image_cache(mut self, cache: impl ImageCacheProvider) -> Self {
        self.image_cache = Some(element_box!(cache, dyn ImageCacheProvider));
        self
    }

    /// Specify a function that determines the order in which children are prepainted.
    ///
    /// The function is called at prepaint time and should return a vector of child indices
    /// in the desired prepaint order. Each index should appear exactly once.
    ///
    /// This is useful when the prepaint of one child affects state that another child reads.
    /// For example, in split editor views, the editor with an autoscroll request should
    /// be prepainted first so its scroll position update is visible to the other editor.
    pub fn with_dynamic_prepaint_order(
        mut self,
        order_fn: impl Fn(&mut Window, &mut App) -> SmallVec<[usize; 8]> + 'static,
    ) -> Self {
        self.prepaint_order_fn = Some(element_box!(order_fn, PrepaintOrder));
        self
    }
}

/// Prepaints `raised` children after their siblings, so that their hitboxes are above the
/// ones they cover. The accessibility tree keeps the written order.
#[inline(never)]
fn prepaint_raised_children_last(
    children: &mut [StackSafe<AnyElement>],
    frame_state: &DivFrameState,
    order_fn: Option<&ElementBox<PrepaintOrder>>,
    containing_bottom: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let order = match order_fn {
        Some(order_fn) => order_fn(window, cx),
        None => (0..children.len()).collect(),
    };
    let mut skipped = Vec::new();
    for ix in order {
        if frame_state.raised.binary_search(&ix).is_ok() {
            skipped.push((ix, window.a11y.nodes.current_child_count()));
        } else if let Some(child) = children.get_mut(ix) {
            child.prepaint(window, cx);
        }
    }

    let mut inserted_nodes = 0;
    for (ix, node_index) in skipped {
        let node_count = window.a11y.nodes.current_child_count();
        let offset = window.sticky_offset(frame_state.child_layout_ids[ix], containing_bottom);
        let offset = offset.unwrap_or_else(|| window.element_offset());
        children[ix].prepaint_at(offset, window, cx);
        inserted_nodes += window
            .a11y
            .nodes
            .move_children_since(node_count, node_index + inserted_nodes);
    }
}

/// A frame state for a `Div` element, which contains layout IDs for its children.
///
/// This struct is used internally by the `Div` element to manage the layout state of its children
/// during the UI update cycle. It holds a small vector of `LayoutId` values, each corresponding to
/// a child element of the `Div`. These IDs are used to query the layout engine for the computed
/// bounds of the children after the layout phase is complete.
pub struct DivFrameState {
    child_layout_ids: SmallVec<[LayoutId; 2]>,
    /// The children that are drawn above their siblings, by index.
    raised: Vec<usize>,
}

impl Styled for Div {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.interactivity.base_style
    }
}

impl InteractiveElement for Div {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl ParentElement for Div {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        #[cfg(feature = "stacker")]
        self.children
            .extend(elements.into_iter().map(StackSafe::new));
        #[cfg(not(feature = "stacker"))]
        self.children.extend(elements);
    }
}

impl Element for Div {
    type RequestLayoutState = DivFrameState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.interactivity.element_id.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.interactivity.source_location()
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        // Nodes with `GenericContainer` should never be reported to accesskit.
        // Equivalent to an HTML div with no role.
        self.interactivity
            .override_role
            .filter(|role| *role != accesskit::Role::GenericContainer)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.interactivity.write_a11y_info(node);
    }

    fn a11y_synthetic_children(
        &mut self,
        _prepaint: &mut Self::PrepaintState,
        builder: &mut crate::A11ySubtreeBuilder,
    ) {
        if let Some(f) = self.interactivity.a11y_synthetic_children.take() {
            f(builder);
        }
    }

    #[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut child_layout_ids = SmallVec::new();
        let image_cache = self
            .image_cache
            .as_mut()
            .map(|provider| provider.provide(window, cx));

        let layout_id = window.with_image_cache(image_cache, |window| {
            self.interactivity.request_layout(
                global_id,
                inspector_id,
                window,
                cx,
                |style, window, cx| {
                    window.with_text_style(style.text_style().cloned(), |window| {
                        child_layout_ids = self
                            .children
                            .iter_mut()
                            .map(|child| child.request_layout(window, cx))
                            .collect::<SmallVec<_>>();
                        window.request_layout(style, child_layout_ids.iter().copied(), cx)
                    })
                },
            )
        });

        (
            layout_id,
            DivFrameState {
                child_layout_ids,
                raised: Vec::new(),
            },
        )
    }

    #[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        let image_cache = self
            .image_cache
            .as_mut()
            .map(|provider| provider.provide(window, cx));

        let has_prepaint_listener = self.prepaint_listener.is_some();
        let mut children_bounds = Vec::with_capacity(if has_prepaint_listener {
            request_layout.child_layout_ids.len()
        } else {
            0
        });

        let mut child_min = point(Pixels::MAX, Pixels::MAX);
        let mut child_max = Point::default();
        self.interactivity
            .update_scroll_anchor(bounds.origin, window);
        let content_size = if request_layout.child_layout_ids.is_empty() {
            if let Some(handle) = &self.interactivity.tracked_scroll_handle {
                handle.set_children(Vec::new());
            }
            // Scroll clamping adds the container's padding to the child extent.
            Default::default()
        } else if let Some(scroll_handle) = self.interactivity.tracked_scroll_handle.as_ref() {
            let mut children = Vec::with_capacity(request_layout.child_layout_ids.len());
            for child_layout_id in &request_layout.child_layout_ids {
                let child_bounds = window.layout_bounds(*child_layout_id);
                child_min = child_min.min(&child_bounds.origin);
                child_max = child_max.max(&child_bounds.bottom_right());
                children.push(child_bounds);
            }
            scroll_handle.set_children(children);
            (child_max - child_min).into()
        } else {
            for child_layout_id in &request_layout.child_layout_ids {
                let child_bounds = window.layout_bounds(*child_layout_id);
                child_min = child_min.min(&child_bounds.origin);
                child_max = child_max.max(&child_bounds.bottom_right());

                if has_prepaint_listener {
                    children_bounds.push(child_bounds);
                }
            }
            (child_max - child_min).into()
        };

        self.interactivity.prepaint(
            global_id,
            inspector_id,
            bounds,
            content_size,
            window,
            cx,
            |style, scroll_offset, hitbox, window, cx| {
                // skip children
                if style.display == Display::None {
                    return hitbox;
                }

                let content_bounds = |window: &mut Window| {
                    let border = style.border_widths.to_pixels(window.rem_size());
                    bounds.extend((window.element_padding() + border).map(|inset| -*inset))
                };
                let scrollport = match style.overflow.y {
                    Overflow::Visible | Overflow::Clip => None,
                    Overflow::Hidden | Overflow::Scroll => Some(content_bounds(window)),
                };

                window.with_image_cache(image_cache, |window| {
                    let prepaint_children = |window: &mut Window| {
                        request_layout.raised =
                            window.raised_children(&request_layout.child_layout_ids);
                        if !request_layout.raised.is_empty() {
                            let mut containing_bottom = content_bounds(window).bottom();
                            if scrollport.is_some() {
                                // The children of a scroll container can use everything that scrolls.
                                containing_bottom =
                                    containing_bottom.max(child_max.y) + scroll_offset.y;
                            }
                            prepaint_raised_children_last(
                                &mut self.children,
                                request_layout,
                                self.prepaint_order_fn.as_ref(),
                                containing_bottom,
                                window,
                                cx,
                            );
                        } else if let Some(order_fn) = &self.prepaint_order_fn {
                            let order = order_fn(window, cx);
                            for idx in order {
                                if let Some(child) = self.children.get_mut(idx) {
                                    child.prepaint(window, cx);
                                }
                            }
                        } else {
                            for child in &mut self.children {
                                child.prepaint(window, cx);
                            }
                        }
                    };
                    window.with_scrollport(scrollport, |window| {
                        window.with_element_offset(scroll_offset, prepaint_children)
                    });

                    if let Some(listener) = self.prepaint_listener.as_ref() {
                        listener(children_bounds, window, cx);
                    }
                });

                hitbox
            },
        )
    }

    #[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let image_cache = self
            .image_cache
            .as_mut()
            .map(|provider| provider.provide(window, cx));

        window.with_image_cache(image_cache, |window| {
            self.interactivity.paint(
                global_id,
                inspector_id,
                bounds,
                hitbox.as_ref(),
                window,
                cx,
                |style, window, cx| {
                    // skip children
                    if style.display == Display::None {
                        return;
                    }

                    if !request_layout.raised.is_empty() {
                        window.paint_raised_children_last(
                            self.children.len(),
                            &request_layout.raised,
                            |ix, window| self.children[ix].paint(window, cx),
                        );
                        return;
                    }

                    for child in &mut self.children {
                        child.paint(window, cx);
                    }
                },
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        AnyElement, Background, Context, FocusHandle, IntoElement, Modifiers, Render, ScrollHandle,
        StyleRefinement, TestAppContext, VisualTestContext, Window, accesskit::Role, div, point,
        prelude::*, px, relative,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    struct TestView(Box<dyn Fn() -> AnyElement>);

    impl Render for TestView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            (self.0)()
        }
    }

    fn open(
        cx: &mut TestAppContext,
        render: impl Fn() -> AnyElement + 'static,
    ) -> VisualTestContext {
        cx.add_window_view(|_, _| TestView(Box::new(render))).1
    }

    /// Scrolls down to `y` and returns the distance of each element from the top of the window.
    fn tops_at<const N: usize>(
        cx: &mut VisualTestContext,
        handle: &ScrollHandle,
        y: f32,
        selectors: [&'static str; N],
    ) -> [f32; N] {
        handle.set_offset(point(px(0.), px(-y)));
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        selectors.map(|selector| cx.debug_bounds(selector).unwrap().top().into())
    }

    fn top_quad(cx: &mut VisualTestContext) -> Background {
        cx.update(|window, _| {
            let quads = window.rendered_frame.scene.quads.iter();
            quads.max_by_key(|quad| quad.order).unwrap().background
        })
    }

    #[gpui::test]
    fn sticky_header_is_pushed_out_by_the_end_of_its_section(cx: &mut TestAppContext) {
        let handle = ScrollHandle::new();
        let cx = &mut open(cx, {
            let handle = handle.clone();
            move || {
                let section = |header: &'static str, label: &'static str| {
                    div()
                        .pb(px(10.))
                        .child(
                            div()
                                .sticky()
                                .top_0()
                                .h(px(20.))
                                .mb(px(5.))
                                .debug_selector(move || header.into())
                                .child(div().size_2().debug_selector(move || label.into())),
                        )
                        .child(div().h(px(95.)))
                };
                div()
                    .id("scroller")
                    .h(px(100.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(section("a", "a-label"))
                    .child(section("b", "b-label"))
                    .into_any_element()
            }
        });

        // Each section is 130 px tall. Its header can go down to 25 px above its padding.
        let selectors = ["a", "a-label", "b"];
        assert_eq!(tops_at(cx, &handle, 0., selectors), [0., 0., 130.]);
        let item_bounds = handle.bounds_for_item(1);
        assert_eq!(tops_at(cx, &handle, 50., selectors), [0., 0., 80.]);
        assert_eq!(tops_at(cx, &handle, 105., selectors), [-10., -10., 25.]);
        assert_eq!(tops_at(cx, &handle, 140., selectors), [-45., -45., 0.]);
        assert_eq!(handle.bounds_for_item(1), item_bounds);
        assert_eq!(tops_at(cx, &handle, 0., selectors), [0., 0., 130.]);
    }

    #[gpui::test]
    fn sticky_child_of_the_scroller_sticks_until_the_content_ends(cx: &mut TestAppContext) {
        let handle = ScrollHandle::new();
        let cx = &mut open(cx, {
            let handle = handle.clone();
            move || {
                let header = |name: &'static str| {
                    div()
                        .sticky()
                        .flex_none()
                        .h(px(20.))
                        .debug_selector(move || name.into())
                };
                div()
                    .id("scroller")
                    .flex()
                    .flex_col()
                    .h(px(100.))
                    .border_2()
                    .pt(px(10.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(header("offset").top(px(8.)))
                    .child(header("without-top").left(px(8.)).bottom(px(8.)))
                    .child(div().flex_none().h(px(500.)))
                    .into_any_element()
            }
        });

        let selectors = ["offset", "without-top"];
        assert_eq!(tops_at(cx, &handle, 0., selectors), [20., 32.]);
        assert_eq!(tops_at(cx, &handle, 1., selectors), [20., 31.]);
        assert_eq!(tops_at(cx, &handle, 200., selectors), [20., -168.]);
        assert_eq!(tops_at(cx, &handle, 450., selectors), [20., -418.]);
    }

    #[gpui::test]
    fn sticky_uses_the_nearest_scroller(cx: &mut TestAppContext) {
        let (outer, inner) = (ScrollHandle::new(), ScrollHandle::new());
        let cx = &mut open(cx, {
            let (outer, inner) = (outer.clone(), inner.clone());
            move || {
                div()
                    .id("outer")
                    .h(px(200.))
                    .overflow_y_scroll()
                    .track_scroll(&outer)
                    .child(
                        div()
                            .id("inner")
                            .h(px(100.))
                            .overflow_y_scroll()
                            .track_scroll(&inner)
                            .child(
                                div()
                                    .sticky()
                                    .top_0()
                                    .h(px(20.))
                                    .debug_selector(|| "inner-header".into()),
                            )
                            .child(div().h(px(300.))),
                    )
                    .child(
                        div()
                            .sticky()
                            .top_0()
                            .h(px(20.))
                            .debug_selector(|| "outer-header".into()),
                    )
                    .child(div().h(px(500.)))
                    .into_any_element()
            }
        });

        tops_at(cx, &outer, 30., []);
        let selectors = ["inner-header", "outer-header"];
        assert_eq!(tops_at(cx, &inner, 50., selectors), [-30., 70.]);
        assert_eq!(tops_at(cx, &outer, 150., selectors), [-150., 0.]);
    }

    #[gpui::test]
    fn stuck_header_covers_the_row_beneath(cx: &mut TestAppContext) {
        let handle = ScrollHandle::new();
        let clicks = Rc::new(RefCell::new(Vec::new()));
        let cx = &mut open(cx, {
            let (handle, clicks) = (handle.clone(), clicks.clone());
            move || {
                let item = |name: &'static str| {
                    let clicks = clicks.clone();
                    div()
                        .id(name)
                        .w(px(100.))
                        .on_click(move |_, _, _| clicks.borrow_mut().push(name))
                };
                div()
                    .id("scroller")
                    .h(px(100.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(
                        item("header")
                            .sticky()
                            .top_0()
                            .h(px(20.))
                            .bg(crate::red())
                            .occlude(),
                    )
                    .child(item("row").h(px(300.)).bg(crate::blue()))
                    .into_any_element()
            }
        });

        tops_at(cx, &handle, 50., []);
        cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
        cx.simulate_click(point(px(10.), px(30.)), Modifiers::default());
        assert_eq!(*clicks.borrow(), ["header", "row"]);

        assert_eq!(top_quad(cx), crate::red().into());
    }

    #[gpui::test]
    fn absolute_child_after_a_sticky_one_covers_it(cx: &mut TestAppContext) {
        let clicks = Rc::new(RefCell::new(Vec::new()));
        let cx = &mut open(cx, {
            let clicks = clicks.clone();
            move || {
                let item = |name: &'static str| {
                    let clicks = clicks.clone();
                    div()
                        .id(name)
                        .size(px(20.))
                        .occlude()
                        .on_click(move |_, _, _| clicks.borrow_mut().push(name))
                };
                div()
                    .size(px(100.))
                    .overflow_hidden()
                    .child(item("header").sticky().top_0().bg(crate::red()))
                    .child(item("overlay").absolute().top_0().bg(crate::blue()))
                    .into_any_element()
            }
        });

        cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
        assert_eq!(*clicks.borrow(), ["overlay"]);
        assert_eq!(top_quad(cx), crate::blue().into());
    }

    #[gpui::test]
    fn sticky_children_keep_their_written_place_for_tab_and_screen_readers(
        cx: &mut TestAppContext,
    ) {
        let handle = ScrollHandle::new();
        let items = ["a", "b", "c", "d", "e", "f"];
        let focus_handles: Vec<FocusHandle> =
            cx.update(|cx| items.map(|_| cx.focus_handle().tab_stop(true)).into());
        let cx = &mut open(cx, {
            let (handle, focus_handles) = (handle.clone(), focus_handles.clone());
            move || {
                let item = |ix: usize| {
                    div()
                        .id(items[ix])
                        .role(Role::Button)
                        .aria_label(items[ix])
                        .track_focus(&focus_handles[ix])
                        .h(px(20.))
                };
                div()
                    .id("scroller")
                    .role(Role::List)
                    .h(px(50.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(item(0))
                    .child(
                        div()
                            .child(item(1).sticky().top_0())
                            .child(item(2))
                            .child(item(3).sticky().top_0()),
                    )
                    .child(item(4))
                    .child(item(5).sticky().top_0())
                    .into_any_element()
            }
        });
        cx.simulate_accessibility_activation();
        tops_at(cx, &handle, 30., []);

        cx.update(|window, cx| {
            let tab_order = items.map(|_| {
                window.focus_next(cx);
                let focused = window.focused(cx);
                focus_handles
                    .iter()
                    .position(|it| Some(it) == focused.as_ref())
            });
            assert_eq!(tab_order, [0, 1, 2, 3, 4, 5].map(Some));

            let update = window.last_a11y_tree_update().unwrap();
            let node = |id| {
                &update
                    .nodes
                    .iter()
                    .find(|(node_id, _)| *node_id == id)
                    .unwrap()
                    .1
            };
            let (_, list) = update
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::List)
                .unwrap();
            let labels: Vec<_> = list
                .children()
                .iter()
                .map(|id| node(*id).label().unwrap())
                .collect();
            assert_eq!(labels, items);
        });
    }

    #[gpui::test]
    fn cached_view_follows_a_scrollport_resized_outside_the_window(cx: &mut TestAppContext) {
        let height = Rc::new(Cell::new(2000.));
        let cx = &mut open(cx, {
            let height = height.clone();
            let view = cx.update(|cx| {
                cx.new(|_| {
                    TestView(Box::new(|| {
                        div()
                            .size_full()
                            .child(
                                div()
                                    .sticky()
                                    .top(relative(0.1))
                                    .h(px(20.))
                                    .debug_selector(|| "header".into()),
                            )
                            .into_any_element()
                    }))
                })
            });
            move || {
                div()
                    .h(px(height.get()))
                    .overflow_hidden()
                    .child(
                        view.clone()
                            .cached(StyleRefinement::default().w_full().h(px(1000.))),
                    )
                    .into_any_element()
            }
        });

        assert_eq!(cx.debug_bounds("header").unwrap().top(), px(200.));
        height.set(3000.);
        cx.update(|window, cx| {
            let root = window.root::<TestView>().unwrap().unwrap();
            root.update(cx, |_, cx| cx.notify());
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        assert_eq!(cx.debug_bounds("header").unwrap().top(), px(300.));
    }
}
