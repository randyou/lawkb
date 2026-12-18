from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from check_dependency_directions import violations


def package(name, *dependencies):
    return {
        "name": name,
        "dependencies": [{"name": dependency} for dependency in dependencies],
    }


class DependencyDirectionTests(unittest.TestCase):
    def test_allowed_graph_has_no_violations(self):
        metadata = {
            "packages": [
                package("lawkb-engine", "serde", "lancedb"),
                package("lawkb-app", "lawkb-engine", "lawkb-llm"),
                package("lawkb-desktop", "lawkb-app", "gpui-kit"),
            ]
        }
        self.assertEqual(violations(metadata), [])

    def test_forbidden_edges_are_reported_once(self):
        metadata = {
            "packages": [
                package("lawkb-engine", "lawkb-app", "lawkb-app"),
                package("lawkb-cli", "lawkb-engine", "gpui-kit"),
            ]
        }
        self.assertEqual(
            violations(metadata),
            [
                "lawkb-cli must not depend on gpui-kit",
                "lawkb-cli must not depend on lawkb-engine",
                "lawkb-engine must not depend on lawkb-app",
            ],
        )

