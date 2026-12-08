"""Regression checks for the review loop page and its StageFlow diagram."""

from pathlib import Path
import re
import unittest


SITE = Path(__file__).resolve().parents[1]
FLOW = (SITE / "src/components/StageFlow.astro").read_text()
PAGE = (SITE / "src/content/docs/docs/concepts/review-loop.mdx").read_text()


def rule(selector):
    match = re.search(r"^  " + re.escape(selector) + r" \{\n(.*?)^  \}", FLOW, re.M | re.S)
    if not match:
        raise AssertionError(f"no CSS rule {selector}")
    return match.group(1)


class StageFlowTests(unittest.TestCase):
    def test_legend_icons_scale_with_their_text(self):
        # Fixed rem sizes let a larger browser font push the letter out of the circle.
        for selector in (".sf-dot", ".sf-person"):
            body = rule(selector)
            self.assertRegex(body, r"width: [\d.]+em;")
            self.assertRegex(body, r"height: [\d.]+em;")
            self.assertIn("flex: none;", body)
        self.assertIn("line-height: 1;", rule(".sf-dot"))

    def test_terminals_use_the_app_word(self):
        self.assertNotRegex(FLOW, r"Shell \d")

    def test_refused_send_back_needs_a_limit(self):
        # The default has no send-back limit.
        for sentence in re.findall(r"[^.']*third[^.']*refused[^.']*", FLOW):
            self.assertIn("limit", sentence)


class ReviewLoopPageTests(unittest.TestCase):
    def test_terminal_5_is_only_the_default(self):
        self.assertNotIn("All stages with their own terminal share", PAGE)
        self.assertNotIn("same Terminal 5 session", PAGE)
        self.assertIn("Terminal 6", PAGE)

    def test_agent_list_is_not_closed(self):
        self.assertNotIn("`copilot` or `cursor`. The same", PAGE)


if __name__ == "__main__":
    unittest.main()
