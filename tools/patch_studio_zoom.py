"""Keep GK-Shot's centered auto camera in the pinned native preview/export renderer."""
from pathlib import Path
import sys

from patch_studio_workflow import edit


def patch_studio_zoom(source: Path):
    cursor = "crates/compositor/src/cursor.rs"
    edit(source, cursor, "const FOLLOW_DEAD_ZONE: f32 = 0.0;",
         "const FOLLOW_DEAD_ZONE: f32 = 0.5;",
         "// GK: target the pointer at the viewport center; keep smoothing and edge limits.\n"
         "const FOLLOW_DEAD_ZONE: f32 = 0.0;")
    edit(source, cursor, "assert!((at(8.0) - 0.75).abs()",
         "assert!((at(8.0) - 0.675).abs()", "assert!((at(8.0) - 0.75).abs()")
    edit(source, cursor, "at(2.5) <= at(4.0)",
         "at(2.0) < at(2.5) && at(2.5) < at(4.0)",
         "at(2.0) < at(2.5) && at(2.5) <= at(4.0)")
    path = source / cursor
    text = path.read_text(encoding="utf8")
    if "fn gk_auto_follow_centers_the_pointer_and_clamps_at_edges()" not in text:
        start = text.index("    #[test]\n    fn the_auto_follow_holds_still_inside_its_dead_zone()")
        end = text.index("    /// L'état du curseur", start)
        test = (Path(__file__).parent / "studio-tests/centered_camera.rs").read_text(encoding="utf8")
        path.write_text(text[:start] + test + "\n" + text[end:], encoding="utf8", newline="\n")
    edit(source, "scripts/build-windows-compositor-addon.mjs", "--release --locked`",
         "build -p compositor-view-napi --release`", "build -p compositor-view-napi --release --locked`")


if __name__ == "__main__":
    patch_studio_zoom(Path(sys.argv[1]).resolve())
