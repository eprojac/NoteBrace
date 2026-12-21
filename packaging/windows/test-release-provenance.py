#!/usr/bin/env python3
"""Offline checks for the release-run and immutable-artifact gate."""

from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import unittest

spec = spec_from_file_location("provenance", Path(__file__).with_name("release-provenance.py"))
gate = module_from_spec(spec)
spec.loader.exec_module(gate)


class ReleaseProvenance(unittest.TestCase):
    def setUp(self):
        self.sha = "c" * 40
        self.tag = "v1.2.3"
        self.repository = {"id": 42, "full_name": gate.REPO}
        self.workflow = {"id": 55, "path": gate.WORKFLOW}
        self.run = {
            "id": 66, "path": gate.WORKFLOW, "workflow_id": 55, "event": "push",
            "head_branch": self.tag, "head_sha": self.sha, "status": "completed",
            "conclusion": "success", "repository": self.repository, "head_repository": self.repository,
            "run_started_at": "2026-12-21T06:00:00Z",
        }
        self.artifact = {
            "id": 77, "name": "packages-windows", "expired": False, "digest": "sha256:" + self.sha + "d" * 24,
            "size_in_bytes": 19_000, "created_at": "2026-12-21T06:01:00Z", "workflow_run": {
                "id": 66, "repository_id": 42, "head_repository_id": 42, "head_sha": self.sha, "head_branch": self.tag,
            },
        }
        self.ref = {"ref": f"refs/tags/{self.tag}", "object": {"type": "commit", "sha": self.sha}}
        self.listing = {"total_count": 1, "artifacts": [self.artifact]}
        self.routes = {
            "": self.repository, "/actions/workflows/release.yml": self.workflow, f"/git/ref/tags/{self.tag}": self.ref,
            "/actions/runs/66": self.run, "/actions/runs/66/artifacts?per_page=100": self.listing,
        }

    def verify(self):
        return gate.verify(self.routes.__getitem__, self.tag, "66")

    def test_expected_artifact(self):
        data = self.verify()
        self.assertEqual(data["artifact_id"], 77)
        self.assertEqual(data["commit_sha"], self.sha)
        self.assertEqual(data["artifact_sha256"], self.artifact["digest"].split(":")[1])

    def test_annotated_tag(self):
        tag_sha = "b" * 40
        self.ref["object"] = {"type": "tag", "sha": tag_sha}
        self.routes[f"/git/tags/{tag_sha}"] = {"sha": tag_sha, "object": {"type": "commit", "sha": self.sha}}
        self.assertEqual(self.verify()["commit_sha"], self.sha)

    def test_reject_moved_tag(self):
        self.ref["object"]["sha"] = "a" * 40
        with self.assertRaisesRegex(ValueError, "not a successful Release"):
            self.verify()

    def test_reject_different_workflow(self):
        self.run["workflow_id"] = 242
        with self.assertRaisesRegex(ValueError, "not a successful Release"):
            self.verify()

    def test_reject_fork_head(self):
        self.run["head_repository"] = {"id": 100, "full_name": "someone/NoteBrace"}
        with self.assertRaisesRegex(ValueError, "another repository"):
            self.verify()

    def test_reject_old_attempt_artifact(self):
        self.artifact["created_at"] = "2026-12-21T05:59:59Z"
        with self.assertRaisesRegex(ValueError, "does not match"):
            self.verify()

    def test_reject_artifact_without_digest(self):
        self.artifact.pop("digest")
        with self.assertRaisesRegex(ValueError, "does not match"):
            self.verify()

    def test_reject_ambiguous_artifacts(self):
        self.listing["artifacts"].append(self.artifact.copy())
        self.listing["total_count"] = 2
        with self.assertRaisesRegex(ValueError, "one packages-windows"):
            self.verify()


if __name__ == "__main__":
    unittest.main(verbosity=2)
