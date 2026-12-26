"""构建分支、包名与应用身份必须一致。只使用合成环境。"""
import unittest
from installer_identity import identity, RELEASE_REF, PROD_ID, VERIFY_ID


class IdentityTests(unittest.TestCase):
    def setUp(self):
        self.env = dict(GITHUB_ACTIONS="true", RUNNER_ENVIRONMENT="github-hosted",
                        RUNNER_ARCH="X64", RUNNER_OS="Windows",
                        GITHUB_REPOSITORY="xiexiuyu-blip/GitHub-Stars-AI-Tools",
                        GITHUB_REF=RELEASE_REF, GITHUB_EVENT_NAME="push")
        self.config = dict(identifier=PROD_ID, productName="Fox Stars Lab", version="2.3.0")

    def test_release_and_verify_are_distinct(self):
        official = identity(self.env, self.config)
        self.assertEqual(official["identifier"], PROD_ID)
        self.assertEqual(official["asset"], "Fox-Stars-Lab_2.3.0_x64-setup.exe")
        for branch in ("main", "feat/win-01-windows-x64"):
            env = dict(self.env, GITHUB_REF="refs/heads/" + branch, GITHUB_EVENT_NAME="workflow_dispatch")
            test = identity(env, self.config)
            self.assertEqual(test["identifier"], VERIFY_ID)
            self.assertEqual(test["asset"], "Fox-Stars-Lab-VERIFY_2.3.0_x64-setup.exe")
            self.assertNotEqual(test["product"], official["product"])

    def test_v230_official_identity_requires_exact_release_ref_and_version(self):
        self.assertEqual(RELEASE_REF, "refs/heads/release/v2.3.0-dual-platform")
        old_ref = "refs/heads/release/v2.2.2-dual-platform"
        for event in ("push", "workflow_dispatch"):
            env = dict(self.env, GITHUB_EVENT_NAME=event)
            self.assertEqual(identity(env, self.config)["mode"], "candidate")
            for ref, version in ((old_ref, "2.2.2"), (old_ref, "2.3.0"),
                                 (RELEASE_REF, "2.2.2"), (RELEASE_REF, "2.3.1"),
                                 ("refs/heads/feat/v230", "2.3.0")):
                with self.subTest(event=event, ref=ref, version=version), self.assertRaises(ValueError):
                    identity(dict(env, GITHUB_REF=ref), dict(self.config, version=version))

    def test_rejects_mismatched_origin_or_mode(self):
        for change in (dict(GITHUB_REF="refs/heads/main"), dict(GITHUB_REF=RELEASE_REF + "-copy"),
                       dict(GITHUB_REPOSITORY="fork/GitHub-Stars-AI-Tools"),
                       dict(GITHUB_EVENT_NAME="pull_request"), dict(RUNNER_ENVIRONMENT="self-hosted"),
                       dict(RUNNER_OS="Linux"), dict(GITHUB_ACTIONS="false"), dict(RUNNER_ARCH="ARM64")):
            with self.assertRaises(ValueError):
                identity(dict(self.env, **change), self.config)
        for change in (dict(version="2.2.1"), dict(identifier=VERIFY_ID), dict(productName="Fox Stars Lab WIN-01")):
            with self.assertRaises(ValueError):
                identity(self.env, dict(self.config, **change))

    def test_runner_smoke_refuses_cross_identity_database(self):
        import os
        from unittest.mock import patch
        from smoke_db import smoke_identity

        with patch.dict(os.environ, {"FSL_RUNNER_SMOKE_ID": PROD_ID}), \
                patch("smoke_db.runner_identity", return_value={"identifier": VERIFY_ID}):
            with self.assertRaises(ValueError):
                smoke_identity()
        with patch.dict(os.environ, {"FSL_RUNNER_SMOKE_ID": PROD_ID}), \
                patch("smoke_db.runner_identity", return_value={"identifier": PROD_ID}):
            self.assertEqual(smoke_identity(), PROD_ID)
