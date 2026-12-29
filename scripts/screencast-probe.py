"""Independent receiver, consent/deny/revoke assertions. Only fixture frames."""
import json
import os
import pathlib
import subprocess
import sys
import time

ROOT = pathlib.Path(os.environ["TMPROOT"])
assert ROOT.name.startswith("bd-portal-screencast.")
SCRIPT = pathlib.Path(os.environ["ROOT"]) / "scripts/screencast-fixture.py"
NODE = "bd-review-fixture-video"
FRAME = 1280 * 800 * 4
ALLOW = b"ALLOW synthetic-output-1 1280x800 cursor-hidden\n"

def nodes():
    objects = json.loads(subprocess.check_output(["pw-dump"], timeout=2))
    return [obj for obj in objects if obj.get("type") == "PipeWire:Interface:Node"
            and obj.get("info", {}).get("props", {}).get("node.name") == NODE]

def wait(test, message, timeout=5):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        if test():
            return
        time.sleep(.1)
    raise AssertionError(message)

def supervisor():
    return subprocess.Popen([sys.executable, str(SCRIPT)], stdin=subprocess.PIPE)

def prepare():
    child = supervisor()
    assert not nodes(), "No stream before approval"
    return child

def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=1)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=1)

def pattern(background):
    # Deliberately synthetic color, full-screen in the disposable compositor.
    return subprocess.Popen([
        "/usr/bin/foot", "-F", "-c", "/dev/null", "-o",
        f"colors-dark.background={background}", "/usr/bin/sleep", "45",
    ], stdout=subprocess.DEVNULL)

def receiver():
    return subprocess.run([
        "gst-launch-1.0", "-q", "pipewiresrc", f"target-object={NODE}",
        "num-buffers=4", "!", "video/x-raw,format=RGBA,width=1280,height=800",
        "!", "fdsink", "fd=1", "sync=false",
    ], check=True, timeout=8, stdout=subprocess.PIPE).stdout

def has_color(data, channel):
    assert len(data) == 4 * FRAME, f"Unexpected frame bytes: {len(data)}"
    # Inspect central pixel in each frame, confirming actual raster source.
    for start in range(0, len(data), FRAME):
        pos = start + (400 * 1280 + 640) * 4
        pixel = data[pos:pos+4]
        if pixel[channel] > 130 and all(pixel[n] < 80 for n in range(3) if n != channel):
            return True
    print("center pixels", [list(data[s+(400*1280 + 640)*4:s+(400*1280+640)*4+4]) for s in range(0,len(data),FRAME)], flush=True)
    return False

assert not nodes()
denied = prepare()
denied.communicate(b"DENY\n", timeout=3)
assert denied.returncode == 0 and not nodes()
wrong = prepare()
wrong.communicate(b"ALLOW other-output 1280x800 cursor-hidden\n", timeout=3)
assert wrong.returncode == 0 and not nodes()
cancelled = prepare()
cancelled.communicate(b"", timeout=3)
assert cancelled.returncode == 0 and not nodes()
red = pattern("da1818")
blue = None
granted = None
try:
    time.sleep(1)
    granted = prepare()
    granted.stdin.write(ALLOW)
    granted.stdin.flush()
    wait(nodes, "approved video node not registered")
    node = nodes()
    assert len(node) == 1 and node[0]["info"]["props"]["media.class"] == "Video/Source"
    assert has_color(receiver(), 0), "first actual compositor color absent"
    blue = pattern("1818da")
    time.sleep(1)
    assert has_color(receiver(), 2), "second actual compositor color absent"
    second_node = nodes()
    assert len(second_node) == 1 and second_node[0]["id"] == node[0]["id"]
    assert second_node[0]["info"]["props"]["object.serial"] == node[0]["info"]["props"]["object.serial"]
    granted.stdin.write(b"REVOKE\n")
    granted.stdin.flush()
    assert granted.wait(timeout=3) == 0
    wait(lambda: not nodes(), "revoked node still registered")
    time.sleep(.25)  # Respect compositor global capture rate limit after revoke.
    # A second grant is independently reviewed. Approver loss while streaming
    # must also tear down the node; it is never replayed from saved approval.
    granted = prepare()
    granted.stdin.write(ALLOW)
    granted.stdin.flush()
    wait(nodes, "second approved node not registered")
    assert has_color(receiver(), 2), "fresh grant did not deliver live pixels"
    granted.stdin.close()
    assert granted.wait(timeout=3) == 0
    wait(lambda: not nodes(), "node remained after approving supervisor EOF")
    print("PASS denial/wrong-target/cancellation create no node; two actual compositor colors on one PipeWire node; revoke and active approver EOF remove real nodes")
finally:
    for child in (granted, blue, red):
        if child:
            stop(child)
