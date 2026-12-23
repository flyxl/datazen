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
