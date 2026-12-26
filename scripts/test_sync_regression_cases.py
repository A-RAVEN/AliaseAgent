"""Only synthetic specification files. Never collect or copy conversation data."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import sync_regression_cases as sync


class RegressionCases(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.main = self.root / 'openspec/specs/example/spec.md'
        self.delta = self.root / 'openspec/changes/change-a/specs/example/spec.md'
        for p in self.main, self.delta:
            p.parent.mkdir(parents=True)
        self.main.write_text(self.req('existing'), encoding='utf-8')

    @staticmethod
    def req(title, result='visible'):
        return (f"### Requirement: Example\n\n#### Scenario: {title}\n"
                f"- **WHEN** opened\n- **THEN** {result}\n- **AND** valid\n")

    def ids(self):
        body = sync.generate(self.root)['cases/example.md']
        return [line.split()[1] for line in body.splitlines() if line.startswith('### S-')]

    def test_added_then_archived(self):
        self.delta.write_text('## ADDED Requirements\n'+self.req('新增'), encoding='utf-8')
        before = self.ids()
        self.assertEqual(2, len(before))
        self.main.write_text(self.req('existing')+self.req('新增'), encoding='utf-8')
        self.delta.rename(self.root / 'archived.md')
        self.assertEqual(before, self.ids())

    def test_overlap_and_changed_assertion(self):
        self.delta.write_text('## MODIFIED Requirements\n'+self.req('existing'), encoding='utf-8')
        self.assertEqual(1, len(self.ids()))
        self.delta.write_text('## MODIFIED Requirements\n'+self.req('existing','hidden'), encoding='utf-8')
        first, second = self.ids()
        self.assertEqual(first.split('.')[0],second.split('.')[0])
        self.assertNotEqual(first,second)

    def test_stale_page_fails_read_only_check(self):
        docs = self.root / 'Docs/Regression'
        with patch.object(sync, 'DOCS', docs), patch.object(sync, 'generate', return_value=sync.generate(self.root)):
            self.assertEqual(0, sync.sync(False))
            self.assertEqual(0, sync.sync(True))
            page = docs / 'cases/example.md'
            page.write_text("missing", encoding='utf-8')
            self.assertEqual(1, sync.sync(True))
            self.assertEqual('missing', page.read_text(encoding='utf-8'))

    def test_missing_verdict_is_rejected(self):
        self.delta.write_text(self.req('invalid').replace('THEN','IF'), encoding='utf-8')
        with self.assertRaises(ValueError):
            self.ids()


if __name__ == '__main__':
    unittest.main()
