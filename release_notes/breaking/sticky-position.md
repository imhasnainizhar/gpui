gpui: Keep a child of a `div` in view while its parent scrolls with
`.sticky().top_0()` or another `top` inset. A section header stays at the top of
the nearest scroll container until its section ends. Only the top edge sticks.
An item of a `list` or `uniform_list` can't be sticky, but a child of the item
can. `Position` has a new `Sticky` variant, which exhaustive matches must handle.
