"""Keep caption settings reachable after a timeline selection takes over the inspector."""
from pathlib import Path
import shutil
import sys


def patch_studio_captions(source: Path):
    inspector = source / "src/components/ai-edition/v4/FloatingInspector.tsx"
    text = inspector.read_text(encoding="utf-8")
    before = 'if (facet === id && open) {'
    after = 'if (!selection && !audioTrackSelected && facet === id && open) {'
    if after not in text:
        if text.count(before) != 1:
            raise RuntimeError("Missing caption inspector navigation anchor")
        inspector.write_text(text.replace(before, after), encoding="utf-8", newline="\n")
    shutil.copy2(
        Path(__file__).with_name("studio-tests") / "CaptionsLifecycle.test.tsx",
        source / "src/components/ai-edition/CaptionsLifecycle.test.tsx",
    )


if __name__ == "__main__":
    patch_studio_captions(Path(sys.argv[1]))
