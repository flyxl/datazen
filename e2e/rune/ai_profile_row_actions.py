#!/usr/bin/env python3
"""Real Native model row mutation and login-free encrypted persistence witness."""
import argparse
import json
from pathlib import Path
import unittest

from ai_model_profile_dialog import (
    ModelProfileDialogJourney, NAME, API_KEY, ENDPOINT, MODEL, SAVE, DIALOG,
)
from offline import key
from scenarios import tap, visible
import run as native


class ModelProfileRows(ModelProfileDialogJourney):
    def test_real_model_rows_duplicate_and_select_default_by_saved_identity(self):
        self.write_theme('light')
        encrypted = self.root / 'ai' / 'profiles.enc'
        self.assertFalse(encrypted.exists())
        route = [tap(.5, 'rail-settings'), tap(1.3, 'settings-nav-ai'),
                 {'t': 1.8, 'type': 'wheel', 'key': 'settings-content', 'dy': -1500}]
        name = 'Model row authority fixture'
        secret = 'model-row-only-synthetic-key'
        size = '1440x900'

        def rows(tree):
            return {node['key'].removesuffix('-name'): node['text']
                    for node in tree['elements']
                    if not node.get('exiting') and (node.get('key') or '').startswith('model-profile-item-')
                    and node['key'].endswith('-name')}

        def read_cipher():
            contents = encrypted.read_bytes()
            self.assertNotIn(secret.encode(), contents)
            self.assertNotIn(name.encode(), contents)
            return contents

        created = self.replay([*route, tap(2.3, 'add-ai-model-button'),
            *self.fill(2.8, NAME, name), *self.fill(3.6, API_KEY, secret),
            *self.fill(4.4, ENDPOINT, 'https://example.invalid/v1'),
            *self.fill(5.2, MODEL, 'synthetic-only-model'), tap(6.4, SAVE),
        ], until=7.3, size=size, theme='light')
        self.assertFalse(visible(created, key=DIALOG))
        initial = rows(created)
        self.assertEqual(list(initial.values()), [name])
        original = next(iter(initial))
        self.assertTrue(visible(created, key=f'{original}-default'))
        before = read_cipher()

        duplicated = self.replay([*route, tap(2.4, f'{original}-duplicate')],
                                 until=3.7, size=size, theme='light')
        duplicate_rows = rows(duplicated)
        self.assertEqual(len(duplicate_rows), 2)
        self.assertEqual(duplicate_rows[original], name)
        copy = next(item for item, label in duplicate_rows.items() if label == f'{name} (Copy)')
        self.assertNotEqual(copy, original)
        self.assertTrue(visible(duplicated, key=f'{original}-default'))
        self.assertFalse(visible(duplicated, key=f'{copy}-default'))
        duplicated_cipher = read_cipher()
        self.assertNotEqual(duplicated_cipher, before)

        designated = self.replay([*route, tap(2.7, f'{copy}-set-default')],
                                  until=4.1, size=size, theme='light')
        self.assertEqual(rows(designated), duplicate_rows)
        self.assertTrue(visible(designated, key=f'{copy}-default'))
        self.assertFalse(visible(designated, key=f'{original}-default'))
        selected_cipher = read_cipher()
        self.assertNotEqual(selected_cipher, duplicated_cipher)
        restarted = self.replay(route, until=3.2, size=size, theme='light')
        self.assertEqual(rows(restarted), duplicate_rows)
        self.assertTrue(visible(restarted, key=f'{copy}-default'))
        self.assertFalse(visible(restarted, key=f'{original}-default'))
        self.assertEqual(read_cipher(), selected_cipher, 'restart does not write')

        cancelled = self.replay([*route, tap(2.4, f'{original}-edit'),
                                 *self.fill(2.9, NAME, 'discarded row edit'), key(3.7, 'Escape')],
                                until=4.3, size=size, theme='light')
        self.assertFalse(visible(cancelled, key=DIALOG))
        self.assertEqual(rows(cancelled), duplicate_rows)
        self.assertEqual(read_cipher(), selected_cipher, 'cancel never writes')

        removed = self.replay([*route, tap(2.7, f'{copy}-delete')],
                              until=4.1, size=size, theme='light')
        self.assertEqual(rows(removed), initial)
        self.assertTrue(visible(removed, key=f'{original}-default'))
        self.assertNotEqual(read_cipher(), selected_cipher)
        final = self.replay(route, until=3.2, size=size, theme='light')
        self.assertEqual(rows(final), initial)
        self.assertTrue(visible(final, key=f'{original}-default'))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--artifacts', type=Path)
    parser.add_argument('--status-json', type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    suite = unittest.TestSuite([ModelProfileRows('test_real_model_rows_duplicate_and_select_default_by_saved_identity')])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if args.status_json:
        args.status_json.write_text(json.dumps({'run': result.testsRun, 'passed': result.testsRun - len(result.failures) - len(result.errors), 'failed': len(result.failures) + len(result.errors), 'skipped': len(result.skipped)}) + '\n')
    return 0 if result.wasSuccessful() else 1


if __name__ == '__main__':
    raise SystemExit(main())
