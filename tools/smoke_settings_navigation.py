"""Select a real settings category even if the native host clamps the viewport."""

from smoke_desktop_navigation import require


def select_category(driver, label):
    c = driver.command
    selector = "label:" + label
    combo = "id:settings-category-select"
    width, height = driver.viewport()

    def centered(row, top=0):
        bounds = row["bounds"]
        x = bounds["x"] + bounds["width"] / 2
        y = bounds["y"] + bounds["height"] / 2
        return row["visible"] and 0 < x < width and top < y < height

    if c("find " + combo):
        c("click " + combo)
        c("wait 150")
        # A short display can virtualize the requested option. Move the
        # highlight with a real key until a pointer target has been rendered.
        for _ in range(12):
            options = c("find " + selector)
            if any(row["role"] == "listitem" and centered(row) for row in options):
                c("click " + selector)
                c("wait 180")
                require(c("find " + combo)[0]["value"] == label,
                        f"Compact selector did not navigate to {label}")
                return
            c("key down")
            c("wait 80")
    else:
        search = c("find id:settings-search")[0]["bounds"]
        rail_top = search["y"] + search["height"]
        x = round(search["x"] + search["width"] / 2)
        y = round((rail_top + height) / 2)
        rewound = False
        for _ in range(12):
            items = [e for e in c("find " + selector) if e["role"] == "treeitem"]
            if not items:
                # Fully clipped rows above the sidebar may be absent from its tree.
                # Start at the top once, then search down in bounded steps.
                delta = -220 if rewound else max(2000, round(height * 3))
                rewound = True
                c(f"scroll {x} {y} 0 {delta}")
                c("wait 130")
                continue
            require(len(items) == 1, f"Ambiguous settings tree item: {label}")
            item = items[0]
            if centered(item, rail_top):
                c("click " + selector)
                c("wait 180")
                require(any(e.get("selected") for e in c("find " + selector)
                            if e["role"] == "treeitem"), f"Sidebar did not navigate to {label}")
                return
            b = item["bounds"]
            delta = -220 if b["y"] + b["height"] / 2 > y else 220
            c(f"scroll {x} {y} 0 {delta}")
            c("wait 130")
    raise RuntimeError(f"Could not reveal settings category {label} in {width}x{height}")
