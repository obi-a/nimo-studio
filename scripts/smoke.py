"""Run the free executable acceptance flow from any checkout path."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve()
    with tempfile.TemporaryDirectory(prefix="nimo-smoke-") as temp:
        root = Path(temp)
        env = os.environ.copy()
        for key in ("OPENROUTER_API_KEY", "OPENROUTER_BASE_URL", "NIMO_ALLOW_MOCK_PROVIDER"):
            env.pop(key, None)
        env["NIMO_CONFIG_HOME"] = str(root / "user-config")

        def run(*arguments, expected=0):
            result = subprocess.run(
                [str(binary), *arguments, "--json"], cwd=root,
                env=env, capture_output=True, text=True, timeout=180,
            )
            assert result.returncode == expected, (arguments, result.stdout, result.stderr)
            value = json.loads(result.stdout)
            assert value["schema"] == "nimo-cli-result/0.1"
            return value["data"]

        run("new", "film", "--template", "demo", "--git")
        project = root / "film"
        prefix = ("--project", str(project))
        run(*prefix, "project", "validate", "--strict")
        assert len(run(*prefix, "scene", "list")) == 2
        assert len(run(*prefix, "shot", "list", "SC001")) == 3
        run(*prefix, "scene", "preflight", "SC001", expected=4)
        before = sorted(str(p.relative_to(project)) for p in project.rglob("*"))
        run(*prefix, "scene", "produce", "SC001", "--dry-run", "--budget-usd", "25")
        assert before == sorted(str(p.relative_to(project)) for p in project.rglob("*"))
        demo = run(*prefix, "demo", "render", "SC001")
        output = project / demo["path"]
        assert demo["fixture"] is True and output.stat().st_size > 0
        assert hashlib.sha256(output.read_bytes()).hexdigest() == demo["sha256"]
        review = run(*prefix, "scene", "render", "SC001")
        assert review["path"] != demo["path"]
        assert demo["sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
        assert review["lip_sync"] == "not_verified"
        run(*prefix, "scene", "render", "SC002", "--allow-partial", expected=9)
        run(*prefix, "costs", "show")
        print("Offline executable smoke passed: scaffold, validate, dry-run, real demo/review MP4, partial slates.")


if __name__ == "__main__":
    main()
