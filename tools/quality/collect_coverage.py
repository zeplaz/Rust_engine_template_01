"""Current-run LLVM coverage, called inside the production heavy-job lock."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "debug_runs/quality"


def test_objects(messages, package_id):
    objects = set()
    for line in messages.splitlines():
        try:
            row = json.loads(line)
        except ValueError:
            continue
        if (row.get("reason") == "compiler-artifact"
                and row.get("package_id") == package_id and row.get("executable")
                and row.get("profile", {}).get("test")):
            objects.add(row["executable"])
    return sorted(objects)


def collect(package):
    if not re.fullmatch(r"[A-Za-z0-9_-]+", package):
        raise ValueError("Expected one Cargo package name")
    OUT.mkdir(parents=True, exist_ok=True)
    export = OUT / "coverage.json"
    export.unlink(missing_ok=True)
    host = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, text=True)
    triple = next(line.split(": ", 1)[1] for line in host.splitlines() if line.startswith("host: "))
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], cwd=ROOT, text=True).strip())
    bin_dir = sysroot / "lib/rustlib" / triple / "bin"
    suffix = ".exe" if os.name == "nt" else ""
    profdata, cov = (bin_dir / (name + suffix) for name in ("llvm-profdata", "llvm-cov"))
    if not all(tool.is_file() for tool in (profdata, cov)):
        raise RuntimeError("Missing matching llvm-tools: rustup component add llvm-tools-preview")
    metadata = json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version=1"], cwd=ROOT, text=True))
    package_id, = [p["id"] for p in metadata["packages"] if p["name"] == package]
    # Never merge profiles left by previous invocations.
    with tempfile.TemporaryDirectory(prefix="coverage-", dir=OUT) as temp:
        run = Path(temp)
        env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target/quality-coverage"),
                   LLVM_PROFILE_FILE=str(run / "%m-%p.profraw"))
        if "CARGO_ENCODED_RUSTFLAGS" in env:
            flags = env["CARGO_ENCODED_RUSTFLAGS"]
            env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(
                part for part in (flags, "-C", "instrument-coverage") if part
            )
        else:
            env["RUSTFLAGS"] = (env.get("RUSTFLAGS", "") + " -C instrument-coverage").strip()
        result = subprocess.run(["cargo", "test", "-p", package, "--tests", "--message-format=json"],
                                cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                text=True, encoding="utf-8", errors="replace")
        (OUT / "coverage-cargo.log").write_text(result.stdout, encoding="utf-8")
        result.check_returncode()
        objects = test_objects(result.stdout, package_id)
        raw = sorted(run.glob("*.profraw"))
        if not objects or not raw:
            raise RuntimeError("No instrumented test binaries or profiles")
        merged = run / "merged.profdata"
        subprocess.run([str(profdata), "merge", "-sparse", "-o", str(merged), *map(str, raw)], check=True)
        candidate = run / "coverage.json"
        with candidate.open("wb") as stream:
            subprocess.run([str(cov), "export", f"-instr-profile={merged}", objects[0],
                            *[f"-object={obj}" for obj in objects[1:]]], stdout=stream, check=True)
        data = json.loads(candidate.read_text(encoding="utf-8"))
        if not any(unit.get("files") for unit in data["data"]):
            raise RuntimeError("LLVM export contains no files")
        candidate.replace(export)
    print(f"Coverage: {package}; {len(objects)} test binaries; {export.relative_to(ROOT)}", flush=True)


if __name__ == "__main__":
    collect(sys.argv[1])
