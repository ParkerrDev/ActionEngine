"""Exercise the installed host dispatch with only a disposable broker on PATH."""
from pathlib import Path
import selectors
import shutil
import subprocess
import sys
import tempfile


def check(root):
    app = shutil.which("pbraincode")
    if not app:
        raise SystemExit("pbraincode is required")
    for name in ("bash", "dirname"):
        (root / name).symlink_to(Path(shutil.which(name)).resolve(strict=True))
    # This stand-in does not parse or execute a request. Its process ID proves
    # cancellation reaches the external process without leaving a wrapper.
    stub = root / "elevate"
    stub.write_text(f"""#!{sys.executable}
import os, signal, sys
assert sys.argv[1:] == ["mcp"]
def stop(*args):
    print("closed", flush=True)
    raise SystemExit(0)
signal.signal(signal.SIGTERM, stop)
print(os.getpid(), flush=True)
signal.pause()
""")
    stub.chmod(0o700)
    env = dict(HOME=str(root), PATH=str(root))
    base = [app, "tool", "elevate"]
    for args in (["run"], ["mcp", "extra"]):
        rejected = subprocess.run(base + args, cwd=root, env=env, timeout=5,
                                  capture_output=True, text=True)
        assert rejected.returncode == 2 and not rejected.stdout
    with subprocess.Popen(base + ["mcp"], env=env, cwd=root, stdout=subprocess.PIPE,
                          stdin=subprocess.DEVNULL, text=True) as child:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                assert selector.select(timeout=5), "no fixture response"
            assert child.stdout.readline().strip() == str(child.pid)
            child.terminate()
            out, _ = child.communicate(timeout=5)
            assert child.returncode == 0 and out.strip() == "closed"
        finally:
            if child.poll() is None:
                child.kill()
    print("Host rejected direct dispatch and extra arguments. Cancellation reached the fixture.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as home:
        check(Path(home))
