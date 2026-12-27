"""One production batch. Called inside the shared heavy-job lock."""
import os
from pathlib import Path
import subprocess
import sys


def main():
    commands = [
        ["node", "tools/quality/clones.mjs"],
        [sys.executable, "tools/quality/python_clones.py"],
        ["node", "tools/quality/sweep.mjs", "round"],
    ]
    package = os.environ.get("QUALITY_COVERAGE_PACKAGE")
    env = dict(os.environ)
    before_coverage = dict(env)
    if package:
        before_coverage.pop("QUALITY_COVERAGE", None)
        commands.append([sys.executable, "tools/quality/collect_coverage.py", package])
        env["QUALITY_COVERAGE"] = "debug_runs/quality/coverage.json"
    commands.append(["node", "tools/quality/sweep.mjs", "prepare"])
    if os.environ.get("QUALITY_MUTATION_BATCH"):
        commands.append(["node", "tools/quality/sweep.mjs", "mutate", os.environ["QUALITY_MUTATION_BATCH"]])
    pqi = ["node", "tools/quality/pqi.mjs"]
    if env.get("QUALITY_COVERAGE"):
        pqi.extend(["--coverage", env["QUALITY_COVERAGE"]])
    commands.append(pqi)
    for command in commands:
        print("Quality round", *command, flush=True)
        # The generated coverage does not exist until collection has succeeded.
        result = subprocess.run(command, cwd=Path(__file__).resolve().parents[2],
                                env=env if command[-1] == "prepare" else before_coverage)
        if result.returncode:
            if command[:3] == ["node", "tools/quality/sweep.mjs", "mutate"]:
                # A below-threshold file is still a valid measurement. Refresh
                # the inventory even if the tool failed before writing it.
                refreshed = subprocess.run(["node", "tools/quality/sweep.mjs", "status"],
                                           cwd=Path(__file__).resolve().parents[2], env=before_coverage)
                if refreshed.returncode == 0:
                    subprocess.run(pqi, cwd=Path(__file__).resolve().parents[2], env=before_coverage)
            return result.returncode
    return 0


if __name__ == "__main__":
    sys.exit(main())
