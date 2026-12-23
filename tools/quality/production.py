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
        ["node", "tools/quality/sweep.mjs", "prepare"],
    ]
    if os.environ.get("QUALITY_MUTATION_BATCH"):
        commands.append(["node", "tools/quality/sweep.mjs", "mutate", os.environ["QUALITY_MUTATION_BATCH"]])
    for command in commands:
        print("Quality round", *command, flush=True)
        result = subprocess.run(command, cwd=Path(__file__).resolve().parents[2])
        if result.returncode:
            return result.returncode
    return 0


if __name__ == "__main__":
    sys.exit(main())
