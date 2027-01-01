"""Verify the ordinary SQLite table quick-filter journey against its real file."""
import os
import json

from offline import OPEN, key
from scenarios import fixture, tap, type_text, visible

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class TableQuickFilterJourney:
    def test_regular_live_table_quick_filter_applies_preserves_and_clears(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8"
        )
        before = self.db.read_bytes()
        opened = [*OPEN, tap(3.0, "tree-table-customers")]
        applied = [
            *opened,
            tap(5.0, "table-quick-filter"),
            type_text(5.3, "customer_name = 'fixture-ada'"),
            key(6.25, "Enter"),
        ]
        filtered = self.replay(applied, until=7.8, theme=THEME)
        self.expect_rendered(filtered, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(filtered, key="cell-1-0"))

        invalid = [
            *applied,
            tap(8.1, "table-quick-filter"),
            key(8.35, "a", cmd=True),
            type_text(8.6, "missing = 1"),
            key(9.2, "Enter"),
        ]
        error = self.replay(invalid, until=10.7, theme=THEME)
        self.expect_rendered(error, key="table-quick-filter-error")
        self.expect_rendered(error, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(error, key="cell-1-0"))

        # Correcting an invalid expression clears its error immediately, but
        # does not execute the partially typed replacement before submit/blur.
        corrected_draft = self.replay(
            [*invalid, tap(11.0, "table-quick-filter"),
             key(11.25, "a", cmd=True), type_text(11.5, "id = 2")],
            until=12.6,
            theme=THEME,
        )
        self.assertFalse(visible(corrected_draft, key="table-quick-filter-error"))
        self.expect_rendered(corrected_draft, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(corrected_draft, key="cell-1-0"))

        cleared = self.replay(
            [
                *invalid,
                tap(11.0, "table-quick-filter"),
                key(11.25, "a", cmd=True),
                key(11.5, "Backspace"),
                key(11.8, "Enter"),
            ],
            until=13.2,
            theme=THEME,
        )
        self.expect_rendered(cleared, text="fixture-ada", within="cell-0-1")
        self.expect_rendered(cleared, text="fixture-lin", within="cell-1-1")
        self.assertFalse(visible(cleared, key="table-quick-filter-error"))
        self.assertEqual(self.db.read_bytes(), before)

    def test_regular_live_table_quick_filter_preserves_or_groups_and_refuses_nested_or(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8"
        )
        before = self.db.read_bytes()
        valid = type_text(5.3, "id = 99 OR (id = 2 AND customer_name = 'fixture-lin')")
        # Type events are staggered by `every`: never submit a valid prefix
        # while the remainder of this long expression is still being typed.
        submitted = valid["t"] + len(valid["text"]) * valid["every"] + 0.4
        applied = [
            *OPEN, tap(3.0, "tree-table-customers"),
            tap(5.0, "table-quick-filter"), valid, key(submitted, "Enter"),
        ]
        settled = submitted + 1.6
        filtered = self.replay(applied, until=settled, theme=THEME)
        self.expect_rendered(filtered, text="fixture-lin", within="cell-0-1")
        self.assertFalse(visible(filtered, key="cell-1-0"))
        self.assertFalse(visible(filtered, key="table-quick-filter-error"))

        # This valid grammar is not a representable flat filter. Were it
        # submitted instead of refused, it would select Ada, not Lin.
        replacement = settled + 0.35
        invalid = type_text(
            replacement + 0.5, "id = 1 AND (customer_name = 'fixture-ada' OR id = 2)"
        )
        refused_at = invalid["t"] + len(invalid["text"]) * invalid["every"] + 0.4
        draft = [
            *applied,
            tap(replacement, "table-quick-filter"),
            key(replacement + 0.25, "a", cmd=True),
            invalid,
        ]
        editing = self.replay(draft, until=refused_at - 0.15, theme=THEME)
        self.expect_rendered(editing, text="fixture-lin", within="cell-0-1")
        self.assertFalse(visible(editing, key="cell-1-0"))
        self.assertFalse(visible(editing, key="table-quick-filter-error"))

        refused = [*draft, key(refused_at, "Enter")]
        refused_settled = refused_at + 1.6
        error = self.replay(refused, until=refused_settled, theme=THEME)
        self.expect_rendered(error, key="table-quick-filter-error")
        self.expect_rendered(
            error, within="table-quick-filter-error",
            text="Filter not applied: this expression groups AND and OR in parentheses. "
                 "Write the conditions one after another, or edit them in the Filter editor.",
        )
        self.expect_rendered(error, text="fixture-lin", within="cell-0-1")
        self.assertFalse(visible(error, key="cell-1-0"))

        clear_at = refused_settled + 0.35
        cleared = self.replay(
            [
                *refused,
                tap(clear_at, "table-quick-filter"),
                key(clear_at + 0.25, "a", cmd=True),
                key(clear_at + 0.5, "Backspace"),
                key(clear_at + 0.8, "Enter"),
            ],
            until=clear_at + 2.3,
            theme=THEME,
        )
        self.expect_rendered(cleared, text="fixture-ada", within="cell-0-1")
        self.expect_rendered(cleared, text="fixture-lin", within="cell-1-1")
        self.assertFalse(visible(cleared, key="table-quick-filter-error"))
        self.assertEqual(self.db.read_bytes(), before)

    def test_regular_live_table_quick_filter_waits_while_typing_and_applies_on_blur_and_tab(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8"
        )
        before = self.db.read_bytes()
        draft = [
            *OPEN, tap(3.0, "tree-table-customers"),
            tap(5.0, "table-quick-filter"), type_text(5.3, "id = 1"),
        ]
        editing = self.replay(draft, until=6.8, theme=THEME)
        self.expect_rendered(editing, text="fixture-ada", within="cell-0-1")
        self.expect_rendered(editing, text="fixture-lin", within="cell-1-1")
        self.assertFalse(visible(editing, key="table-quick-filter-error"))

        blurred = [*draft, tap(7.15, "navigator-filter-input")]
        applied = self.replay(blurred, until=8.8, theme=THEME)
        self.expect_rendered(applied, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(applied, key="cell-1-0"))

        tabbed = self.replay(
            [
                *blurred,
                tap(9.15, "table-quick-filter"),
                key(9.4, "a", cmd=True),
                type_text(9.65, "id = 2"),
                key(10.4, "Tab"),
            ],
            until=12.0,
            theme=THEME,
        )
        self.expect_rendered(tabbed, text="fixture-lin", within="cell-0-1")
        self.assertFalse(visible(tabbed, key="cell-1-0"))
        self.assertFalse(visible(tabbed, key="table-quick-filter-error"))
        self.assertEqual(self.db.read_bytes(), before)
