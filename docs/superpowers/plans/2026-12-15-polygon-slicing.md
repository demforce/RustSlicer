# General polygon slicing implementation plan

**Goal:** Slice concave sections, angled holes and material islands while keeping the legacy rectangle/convex results stable.
**Architecture:** Convert closed oriented contours to the existing one-micrometre integer grid; use pinned, pure Rust iOverlay to classify filled regions and produce inset centerlines. Intersect horizontal scanlines with each inset polygon and pair sorted intersections. Stop rather than silently dropping a whole component or returning a partial job beyond resource limits.
**Acceptance:** Import original binary STL fixtures, slice an L prism, a square with diamond hole, a solid island inside a hole and a mixed set with a vanished thin component. Verify entire extrusion segments, not just endpoints or midpoint in a hole. Run the core and desktop suites; no native printer output or viewport changes.
**Constraints:** Version and lockfiles checked against Rust 1.91.1. Use generated fixtures only. Keep the simulation-only export warning.
