"""Development-only transport supervisor; no host, portal or recorded capture."""
import os
import pathlib
import select
import signal
import stat
import subprocess
import sys
import time

FRAME_BYTES = 1280 * 800 * 4
ROOT = pathlib.Path(os.environ.get("TMPROOT", ""))
RUNTIME = ROOT / "run"
ALLOW = b"ALLOW synthetic-output-1 1280x800 cursor-hidden\n"
NODE = "bd-review-fixture-video"
TERMINATING = False

def private_fixture():
    if not (
        os.getuid() == 0
        and os.environ.get("BD_SCREENCAST_FIXTURE") == "private"
        and ROOT.parent == pathlib.Path("/tmp")
        and ROOT.name.startswith("bd-portal-screencast.")
        and pathlib.Path(os.environ.get("XDG_RUNTIME_DIR", "")) == RUNTIME
        and RUNTIME.resolve() == RUNTIME
        and os.environ.get("PIPEWIRE_RUNTIME_DIR") == str(RUNTIME)
        and os.environ.get("PIPEWIRE_REMOTE") == "pipewire-0"
        and os.environ.get("WAYLAND_DISPLAY") == "bd-dragon-1"
        and "DISPLAY" not in os.environ and "WAYLAND_SOCKET" not in os.environ
        and (RUNTIME.stat().st_mode & 0o777) == 0o700
        and all(stat.S_ISSOCK((RUNTIME / n).lstat().st_mode)
                for n in ("bd-dragon-1", "pipewire-0"))
        and any(line.split(" - ")[0].split()[4] == "/tmp" and
                line.split(" - ")[1].startswith("tmpfs ")
                for line in pathlib.Path("/proc/self/mountinfo").read_text().splitlines())
    ):
        raise SystemExit("Refusing non-private screen transport fixture")

def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=1)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=1)

def request_stop(*_):
    global TERMINATING
    TERMINATING = True

def consent():
    # Read exactly one bounded line without buffering a later revoke command.
    deadline = time.monotonic() + 15
    data = bytearray()
    while len(data) <= len(ALLOW) and not TERMINATING and time.monotonic() < deadline:
        if not select.select([sys.stdin], [], [], .1)[0]:
            continue
        byte = os.read(sys.stdin.fileno(), 1)
        if not byte:
            return False
        data.extend(byte)
        if byte == b"\n":
            return data == ALLOW
    return False

def revoked():
    # Any explicit message or loss of the approving supervisor revokes access.
    return TERMINATING or bool(select.select([sys.stdin], [], [], 0)[0])

def main():
    private_fixture()
    signal.signal(signal.SIGTERM, request_stop)
    signal.signal(signal.SIGINT, request_stop)
    print("Review: synthetic-output-1, 1280x800, cursor hidden, private PipeWire; ALLOW exactly or cancel", flush=True)
    if not consent():
        print("Denied; no source created", flush=True)
        return
    if revoked():
        return
    producer = subprocess.Popen([
        "/usr/bin/gst-launch-1.0", "-q", "fdsrc", "fd=0", "!", "rawvideoparse",
        "format=rgba", "width=1280", "height=800", "framerate=5/1",
        "!", "pipewiresink", "mode=provide", "sync=false",
        "stream-properties=props,node.name=" + NODE + ",media.class=Video/Source",
    ], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=sys.stderr)
    deadline = time.monotonic() + 30
    try:
        fd = producer.stdin.fileno()
        os.set_blocking(fd, False)
        while producer.poll() is None and time.monotonic() < deadline and not revoked():
            # Each frame is freshly captured from the exact disposable output.
            # No screenshots are written, and geometry change fails closed.
            capture = subprocess.Popen([os.environ["CAPTURE"], "--raw-fixture"],
                                       stdout=subprocess.PIPE, stderr=sys.stderr)
            try:
                capture_end = time.monotonic() + 2
                while not revoked() and time.monotonic() < capture_end:
                    try:
                        frame, _ = capture.communicate(timeout=.1)
                        break
                    except subprocess.TimeoutExpired:
                        continue
                else:
                    return
                if revoked():
                    return
                if capture.returncode or len(frame) != FRAME_BYTES:
                    raise RuntimeError("Capture failed or output geometry changed")
            finally:
                stop(capture)
            pending = memoryview(frame)
            end = min(deadline, time.monotonic() + 5)
            while pending:
                if revoked() or time.monotonic() > end:
                    return
                readable, writable, _ = select.select([sys.stdin], [fd], [], 0.1)
                if readable:
                    return
                if writable:
                    try:
                        pending = pending[os.write(fd, pending):]
                    except BlockingIOError:
                        pass
            # Bounded one-frame handoff, no queued backlog.
            if revoked() or select.select([sys.stdin], [], [], 0.2)[0]:
                return
    finally:
        stop(producer)
        producer.stdin.close()
        print("Closed; producer reaped", flush=True)

if __name__ == "__main__":
    main()
