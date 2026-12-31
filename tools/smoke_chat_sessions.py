"""Native driver regression for M3 session navigation and opt-in history.

Uses temporary workspace/preferences only, never a real user workspace or model.
Run after building lawkb-desktop with the driver feature on an interactive test
machine (Linux can use Xvfb). Not a real screen-reader/IME validation.
"""
import argparse
import json
import os
from pathlib import Path
import queue
import subprocess
import threading
import tempfile
import sys

from smoke_desktop_navigation import ROOT, require, stage


class NativeDriver:
    """Single native driver process, allowing bounded viewport-aware scrolling."""

    def __init__(self, exe, env, root):
        self.exe, self.env, self.root = exe, env, root
        self.replies = queue.Queue()

    def __enter__(self):
        self.stderr = (self.root / "driver-stderr.log").open("wb")
        self.child = subprocess.Popen([self.exe], cwd=self.exe.parent, env=self.env,
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.stderr)

        def reader():
            try:
                for line in self.child.stdout:
                    if line.startswith(b'{"'):
                        self.replies.put(json.loads(line))
            finally:
                self.replies.put(None)

        self.thread = threading.Thread(target=reader, daemon=True)
        self.thread.start()
        return self

    def _request(self, line):
        require(self.child.poll() is None, f"Driver exited before {line!r}")
        self.child.stdin.write((line + "\n").encode("utf-8"))
        self.child.stdin.flush()
        try:
            result = self.replies.get(timeout=20)
        except queue.Empty as error:
            raise RuntimeError(f"Driver did not respond to {line!r}") from error
        require(result is not None and result.get("ok"),
                f"Driver command {line!r} failed: {(result or {}).get('error')}")
        return result

    def command(self, line):
        return self._request(line).get("elements", [])

    def viewport(self):
        """Hosts may clamp the requested window to the available display."""
        targets = [w for w in self._request("windows")["windows"] if w["target"]]
        require(len(targets) == 1, f"Expected one driver target, got {targets}")
        return targets[0]["width"], targets[0]["height"]

    def run(self, script):
        rows = []
        for line in script.splitlines():
            if line.strip():
                reply = self._request(line)
                if "elements" in reply:
                    rows.append(reply["elements"])
        return rows

    def __exit__(self, exc_type, exc, tb):
        try:
            if self.child.poll() is None:
                try:
                    self.command("quit")
                finally:
                    try:
                        self.child.wait(timeout=8)
                    except subprocess.TimeoutExpired:
                        self.child.kill()
                        self.child.wait()
        finally:
            self.child.stdin.close()
            self.child.stdout.close()
            self.stderr.close()
        if exc_type is None:
            require(self.child.returncode == 0, f"Driver exited with {self.child.returncode}")


def drive(exe, env, script, *, timeout=60):
    commands = [line for line in script.splitlines() if line.strip()]
    try:
        result = subprocess.run([exe], input=script.encode("utf-8"), env=env,
                                cwd=exe.parent, capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired as error:
        # Windows may not supply partial pipe output. Never print typed text or paths.
        completed = sum(line.startswith(b'{"') and line.endswith(b"}")
                        for line in (error.stdout or b"").splitlines())
        raise RuntimeError(f"Desktop driver timed out after {timeout}s, "
                           f"captured replies={completed}/{len(commands)}") from None
    replies = [json.loads(line) for line in result.stdout.splitlines() if line.startswith(b'{"')]
    for index, reply in enumerate(replies):
        if not reply.get("ok"):
            command = commands[index] if index < len(commands) else "<unknown>"
            raise RuntimeError(f"Driver command {index + 1} ({command!r}) failed: {reply.get('error')}")
    if result.returncode != 0:
        startup = Path(env["LAWKB_DESKTOP_STARTUP_LOG"])
        log = startup.read_text(encoding="utf-8", errors="replace")[-2500:] if startup.is_file() else "<missing>"
        stderr = result.stderr.decode("utf-8", errors="replace")[-2500:]
        raise RuntimeError(f"Desktop driver exit: {result.returncode} (0x{result.returncode & 0xffffffff:08x}); "
                           f"replies={len(replies)}, stderr={stderr!r}, startup={log!r}")
    require(bool(replies), "No driver responses")
    return [reply["elements"] for reply in replies if "elements" in reply]


def field_value(elements):
    require(len(elements) == 1 and elements[0]["visible"], "Expected one visible query input")
    return elements[0]["value"]


def smoke(binaries, root):
    exe = stage(binaries, root / "desktop", "desktop")
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_"))}
    env["PATH"] = os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else os.defpath
    prefs = root / "preferences"
    workspace = root / "workspace"
    workspace.mkdir()
    prefs.mkdir()
    env.update(LAWKB_DRIVER_CONFIG_DIR=str(prefs),
               LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
               LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"),
               GPUI_KIT_DRIVER="stdin",
               GPUI_KIT_DRIVER_SIZE="1200x800")
    for size in ("1440x920", "780x860", "760x520"):
        welcome, folder = drive(exe, dict(env, GPUI_KIT_DRIVER_SIZE=size), """wait 550
find label:选择工作区
click label:选择工作区
wait 250
find id:workspace-input
quit
""")
        require(len(welcome) == 1 and welcome[0]["visible"], f"{size} missing workspace entry")
        require(len(folder) == 1 and folder[0]["focused"], f"{size} workspace entry lost focus")

    for size in ("1440x920", "780x860"):
        wide = size == "1440x920"
        first = "click label:收起会话栏" if wide else ""
        close = "click label:收起会话栏" if wide else """key shift-tab
key shift-tab
key shift-tab
wait 100
find label:设置
key tab
wait 100
find label:收起会话栏
key f6
wait 100
find id:find-chat
key escape"""
        checks = drive(exe, dict(env, GPUI_KIT_DRIVER_SIZE=size), f"""wait 550
click label:输入法律问题
type 草稿保留
{first}
wait 160
find id:find-chat
find label:设置
click label:展开会话栏
wait 180
find id:find-chat
{close}
wait 180
find id:find-chat
find label:输入法律问题
quit
""")
        if not wide:
            for label, fields in zip(("reverse Tab", "forward Tab", "F6"), checks[3:6]):
                require(len(fields) == 1 and fields[0]["focused"], f"Drawer focus escaped via {label}")
            log = Path(env["LAWKB_DESKTOP_STARTUP_LOG"]).read_text(encoding="utf-8")
            require("drawer focus wrapped: rail reverse" in log and
                    "drawer focus wrapped: rail forward" in log,
                    "Rail endpoints must wrap before the platform Tab action")
            del checks[3:6]
        require(len(checks) == 5, f"{size} rail driver response count")
        hidden, settings, shown, closed, draft = checks
        require(not hidden and not closed and len(settings) == 1, f"{size} rail visibility")
        require(len(shown) == 1 and shown[0]["focused"], f"{size} missing rail focus")
        require(field_value(draft) == "草稿保留" and draft[0]["focused"], f"{size} draft or focus lost")
    snapshots = drive(exe, env, f"""wait 500
click label:输入法律问题
type 草稿甲
find label:输入法律问题
key {"cmd" if sys.platform == "darwin" else "ctrl"}-n
wait 200
find label:输入法律问题
click label:输入法律问题
type 草稿乙
click "label:新对话 1"
wait 200
find label:输入法律问题
click id:find-chat
type 新对话 2
wait 200
find "label:当前会话：新对话 1"
click "label:新对话 2"
wait 200
find label:输入法律问题
click label:设置
wait 200
find id:find-chat
type {json.dumps(str(workspace), ensure_ascii=False)}
click label:打开工作区
wait 1300
click label:返回对话
wait 200
quit
""")
    require(len(snapshots) == 6, "Missing session driver observations")
    require([field_value(snapshots[i]) for i in (0, 1, 2, 4)] == ["草稿甲", "", "草稿甲", "草稿乙"],
            "Session-local drafts were lost or shared")
    require(snapshots[3] == [] and snapshots[5] == [], "Filtered or inactive controls remained exposed")
    archive = workspace / ".lawkb-desktop" / "history.json"
    require(not archive.exists(), "Session history was written without opt-in")

    drive(exe, env, """wait 1600
click label:新建会话
wait 200
click label:输入法律问题
type 未提交隐私草稿
click label:在此工作区保存历史
wait 400
quit
""")
    data = json.loads(archive.read_bytes())
    require(data["schema_version"] == 1 and len(data["sessions"]) == 2, "Opt-in history was not committed")
    require("未提交隐私草稿" not in archive.read_text(encoding="utf-8"), "Unsubmitted draft was persisted")
    snapshots = drive(exe, env, """wait 1600
find "label:新对话 1"
find label:输入法律问题
click label:清除会话历史
wait 150
click label:确认清除历史
wait 200
find "label:新对话 1"
quit
""")
    require(len(snapshots) == 3 and len(snapshots[0]) == 1, "Saved session not recovered")
    require(field_value(snapshots[1]) == "", "Unsubmitted draft recovered from disk")
    require(snapshots[2] == [] and not archive.exists(), "History was not cleared")
    print("PASS: session-local drafts, searching, page isolation, default no history, opt-in/restart/clear")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lawkb-session-smoke-") as directory:
        smoke(args.bin_dir.resolve(), Path(directory))
