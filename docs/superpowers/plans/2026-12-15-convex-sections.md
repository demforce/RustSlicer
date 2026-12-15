# Convex sections implementation plan

**Goal:** Extend the approved Rust slicing-to-preview-to-export flow to single convex sections with diagonal faces, preserving all existing rectangular behavior.
**Architecture:** Keep the existing rectangular path for multiple rectangular contours. For one nonrectangular ring, validate convexity, build inset contours by clipping against inward half planes, and clip solid raster rows to the same inset geometry.
**Constraints:** No new dependencies, STL only, and preview/simulation export still share the same moves. No capability to send G-code to hardware.
**Tests:** A triangular prism and a non-axis-aligned quadrilateral must produce shell and infill paths inside the section. A collapsed inset must fail; a concave section must not be silently filled. Preserve the existing rectangular hole, width, and export regressions.
**Acceptance:** Run the core and desktop suites; run the `inspect` example on a generated STL and verify the actual exported coordinates; document remaining restrictions.
