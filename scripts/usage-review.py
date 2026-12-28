#!/usr/bin/env python3
"""Drives the real application as a person does, for the usage review the owner asks for.

The application runs on a virtual screen, in a home folder, a session bus and a runtime
folder of its own: nothing of the owner's session, data or settings is reachable, whatever
build is given. Nothing here reads the page's code: what the tester gets is a picture and the
controls in sight, numbered; what they give is a click, a key, a text.

Use: python3 scripts/usage-review.py <run> <command>, <run> a folder that holds one run.

  start --app <binary> [--lang fr|de|en]   a first start, in an empty home
  look                                     a picture, and the controls in sight
  click <n> | click <x> <y>                a control of the last look, or a point
  type <text> | key <name>                 the keyboard, where the cursor is
  fill <n> <text> | choose <n> <label>     a field, a list
  hover <n>                                the mouse stays on a control: look, then
  scroll <n> <pixels> [--side]             the wheel, at a control
  window <width> <height>                  the size a person would give it
  reopen                                   closes the application and opens it again
  pick <file>                              the file the import's file dialog will give (debug build)
  agent connect <command> | tools | call <tool> [<json>] | answer
                                           an AI agent, by the command the settings give
  stop                                     closes everything; the pictures stay
  tour                                     every screen, and every tool an agent was offered
  check <report> [--tour all|<name>,...]   whether the report covers every journey, and the
                                           tour or the part of it that was to be played
"""

import argparse
import json
import os
import re
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
JOURNEYS = ROOT / ".claude/skills/usage-review/journeys.md"
SCREENS = ROOT / "docs/surfaces/window.md"
TOOLS = "tools.json"
PICKED = "import.csv"
DRIVER = Path.home() / ".cargo/bin/tauri-driver"
SCREEN = "1600x1000x24"
# Leaves the screen's name and key in the file given first, then runs the rest.
NOTE_SCREEN = 'printf "%s\\n%s" "$DISPLAY" "$XAUTHORITY" > "$1"; shift; exec "$@"'
LANGUAGES = {"fr": "fr_FR", "de": "de_DE", "en": "en_US"}
KEYS = {
    "Enter": "\ue007", "Tab": "\ue004", "Escape": "\ue00c", "Backspace": "\ue003",
    "Delete": "\ue017", "Up": "\ue013", "Down": "\ue015", "Left": "\ue012",
    "Right": "\ue014", "Home": "\ue011", "End": "\ue010", "Space": " ",
}
CONTROL = "\ue009"
ELEMENT = "element-6066-11e4-a52e-4f735466cecf"

# The controls a person could reach now: in the window, and not under something else.
CONTROLS = r"""
const wanted = 'a[href],button,input,select,textarea,summary,[role=button],[role=tab],' +
  '[role=menuitem],[role=option],[role=checkbox],[role=switch],[role=combobox],' +
  '[tabindex]:not([tabindex="-1"])';
const text = (s) => (s || '').replace(/\s+/g, ' ').trim().slice(0, 90);
return [...document.querySelectorAll(wanted)].flatMap((el) => {
  const box = el.getBoundingClientRect();
  const x = box.left + box.width / 2, y = box.top + box.height / 2;
  if (!box.width || !box.height || x < 0 || y < 0 || x > innerWidth || y > innerHeight) return [];
  const top = document.elementFromPoint(x, y);
  if (!top || !(el.contains(top) || top.contains(el) || top.closest('label')?.contains(el))) return [];
  const shown = text(el.innerText) || text(el.labels?.[0]?.innerText) || text(el.placeholder);
  const name = shown ? '"' + shown + '"'
    : el.title ? 'icon, "' + text(el.title) + '" on hover'
    : 'no text on screen (read aloud: "' + text(el.getAttribute('aria-label')) + '")';
  const kind = el.getAttribute('role') || (el.tagName === 'INPUT' ? el.type : el.tagName.toLowerCase());
  const value = 'checked' in el && /checkbox|radio/.test(el.type) ? (el.checked ? ' [ticked]' : ' [not ticked]')
    : el.tagName === 'SELECT' ? ' = "' + text(el.selectedOptions[0]?.text) + '" among ' +
        [...el.options].slice(0, 25).map((o) => text(o.text)).join(' | ')
    : 'value' in el && el.value && el.tagName !== 'BUTTON' ? ' = "' + text(el.value) + '"' : '';
  const off = el.disabled || el.getAttribute('aria-disabled') === 'true' ? ' (disabled)' : '';
  return [{ el, at: [Math.round(x), Math.round(y)], line: kind + ' ' + name + value + off + ' at ' + Math.round(x) + ',' + Math.round(y) }];
});
"""


class Refused(Exception):
    """What the tester asked cannot be done; the message says why."""


class Run:
    """One run: its folder, and what the next command needs to go on."""

    def __init__(self, folder: Path):
        self.folder = folder
        self.file = folder / "run.json"
        self.state = json.loads(self.file.read_text(encoding="utf-8")) if self.file.exists() else {}

    def save(self) -> None:
        self.file.write_text(json.dumps(self.state, indent=1), encoding="utf-8")

    def request(self, method: str, path: str, body: dict | None = None):
        url = f"http://127.0.0.1:{self.state['port']}{path}"
        data = json.dumps(body or {}).encode() if method == "POST" else None
        request = urllib.request.Request(
            url, data=data, method=method, headers={"Content-Type": "application/json"}
        )
        try:
            with urllib.request.urlopen(request, timeout=60) as answer:
                return json.load(answer)["value"]
        except urllib.error.HTTPError as error:
            told = json.load(error)["value"]
            raise Refused(f"{told['error']}: {told['message'].partition(chr(10))[0]}") from None

    def session(self, method: str, path: str, body: dict | None = None):
        if "session" not in self.state:
            raise Refused("the application is not running: start it first")
        return self.request(method, f"/session/{self.state['session']}{path}", body)

    def control(self, number: str) -> dict:
        controls = self.state.get("controls", [])
        if not number.isdigit() or not 1 <= int(number) <= len(controls):
            raise Refused(f"no control {number} in the last look, which had {len(controls)}")
        return controls[int(number) - 1]

    def resize(self, width: int, height: int) -> None:
        self.session("POST", "/window/rect", {"x": 0, "y": 0, "width": width, "height": height})

    def open_window(self) -> None:
        wanted = {"alwaysMatch": {"tauri:options": {"application": self.state["app"]}}}
        self.state["session"] = self.request("POST", "/session", {"capabilities": wanted})["sessionId"]
        self.state["controls"] = []
        self.save()
        for _ in range(60):
            if self.session("POST", "/execute/sync", {"script": CONTROLS, "args": []}):
                # In the corner: a point of the picture is then a point of the page.
                self.session("POST", "/window/rect", {"x": 0, "y": 0})
                return
            time.sleep(0.5)
        raise Refused("the window opened with nothing to click: is it built with its screens?")


def isolated_environment(runtime: Path, language: str) -> dict[str, str]:
    """The environment of the run. Only what is named here passes from the owner's session."""
    home = runtime / "home"
    home.mkdir(exist_ok=True)
    locale = f"{LANGUAGES[language]}.UTF-8"
    return {
        "PATH": os.environ["PATH"],
        "USER": os.environ.get("USER", "tester"),
        "HOME": str(home),
        "XDG_DATA_HOME": str(home / ".local/share"),
        "XDG_CONFIG_HOME": str(home / ".config"),
        "XDG_CACHE_HOME": str(home / ".cache"),
        "XDG_STATE_HOME": str(home / ".local/state"),
        "XDG_RUNTIME_DIR": str(runtime),
        "TMPDIR": str(runtime),
        "GDK_BACKEND": "x11",
        "LANG": locale,
        "LC_ALL": locale,
        "LANGUAGE": language,
        "LOCPATH": str(runtime / "locale"),
        # The import's file: no tool drives the system's file dialog.
        "FOLIONEER_E2E_PICKED_FILE": str(home / PICKED),
    }


def make_locale(runtime: Path, language: str) -> None:
    """The run's language, which this computer may not have installed: without it, the
    window falls back to English."""
    folder = runtime / "locale"
    folder.mkdir()
    name = LANGUAGES[language]
    made = ["localedef", "-i", name, "-f", "UTF-8", str(folder / f"{name}.UTF-8")]
    try:
        subprocess.run(made, check=True, capture_output=True)
    except (OSError, subprocess.CalledProcessError) as error:
        raise Refused(f"this computer cannot give the window its language, {name}: {error}") from None


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def start(run: Run, app: Path, language: str) -> None:
    if run.folder.exists() and any(run.folder.iterdir()):
        raise Refused(f"{run.folder} is not empty: a first start needs a folder of its own")
    if not app.is_file():
        raise Refused(f"no application at {app}: build it first")
    run.folder.mkdir(parents=True, exist_ok=True)
    # The home and the sockets are here, removed by `stop`: a socket's path has a short
    # limit, which a run's folder may pass.
    runtime = Path(tempfile.mkdtemp(prefix="usage-", dir="/tmp"))
    run.state = {"runtime": str(runtime)}
    run.save()
    make_locale(runtime, language)
    port, native = free_port(), free_port()
    with (run.folder / "driver.log").open("w", encoding="utf-8") as log:
        driver = subprocess.Popen(
            ["dbus-run-session", "--", "xvfb-run", "--auto-servernum", "-s", f"-screen 0 {SCREEN}",
             "sh", "-c", NOTE_SCREEN, "sh", str(runtime / "screen"),
             str(DRIVER), "--port", str(port), "--native-port", str(native)],
            env=isolated_environment(runtime, language),
            stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True,
        )
    run.state = {"app": str(app.resolve()), "port": port, "driver": driver.pid,
                 "runtime": str(runtime), "language": language, "pictures": 0}
    run.save()
    for _ in range(100):
        try:
            run.request("GET", "/status")
            break
        except OSError:
            time.sleep(0.2)
    else:
        raise Refused(f"the driver did not start: {run.folder / 'driver.log'}")
    run.open_window()


def picture_screen(run: Run, picture: Path) -> None:
    """The whole screen: the page's own picture lacks what the system draws over it, a
    field's refusal or an open list."""
    if not shutil.which("import"):
        raise Refused("no `import` command to take the picture: install ImageMagick")
    display, key = (Path(run.state["runtime"]) / "screen").read_text(encoding="utf-8").split("\n")
    subprocess.run(
        ["import", "-window", "root", str(picture)], check=True, timeout=30,
        env={"PATH": os.environ["PATH"], "DISPLAY": display, "XAUTHORITY": key},
    )


def look(run: Run) -> str:
    controls = run.session("POST", "/execute/sync", {"script": CONTROLS, "args": []})
    run.state["controls"] = [{"id": c["el"][ELEMENT], "at": c["at"]} for c in controls]
    run.state["pictures"] += 1
    picture = run.folder / f"{run.state['pictures']:03}.png"
    picture_screen(run, picture)
    run.save()
    lines = [f"{n}. {control['line']}" for n, control in enumerate(controls, 1)]
    return "\n".join([f"picture: {picture}", *lines])


def point(run: Run, where: list[str]) -> dict:
    """Where the mouse goes: the place the last look showed the control at, or the given one."""
    x, y = run.control(where[0])["at"] if len(where) == 1 else map(int, where)
    return {"origin": "viewport", "x": x, "y": y}


def click(run: Run, where: list[str]) -> None:
    press = [{"type": "pointerDown", "button": 0}, {"type": "pointerUp", "button": 0}]
    mouse(run, where, press)


def mouse(run: Run, where: list[str], then: list[dict]) -> None:
    move = {"type": "pointerMove", "duration": 50, **point(run, where)}
    act(run, {"type": "pointer", "id": "mouse", "actions": [move, *then]})


def act(run: Run, source: dict) -> None:
    run.session("POST", "/actions", {"actions": [source]})


def press_keys(run: Run, text: str) -> None:
    strokes = [{"type": kind, "value": key} for key in text for kind in ("keyDown", "keyUp")]
    act(run, {"type": "key", "id": "keyboard", "actions": strokes})


def fill(run: Run, number: str, text: str) -> None:
    """The field's text replaced as by hand: a click, everything selected, then the keys."""
    click(run, [number])
    held = [("keyDown", CONTROL), ("keyDown", "a"), ("keyUp", "a"), ("keyUp", CONTROL)]
    act(run, {"type": "key", "id": "keyboard",
              "actions": [{"type": kind, "value": key} for kind, key in held]})
    press_keys(run, KEYS["Backspace"] + text)


def choose(run: Run, number: str, label: str) -> None:
    found = "return [...arguments[0].options].find((o) => o.text.trim() === arguments[1]) ?? null"
    option = run.session("POST", "/execute/sync",
                         {"script": found, "args": [{ELEMENT: run.control(number)["id"]}, label]})
    if option is None:
        raise Refused(f"the list has no {label!r}")
    run.session("POST", f"/element/{option[ELEMENT]}/click")


def scroll(run: Run, number: str, pixels: int, side: bool) -> None:
    turned = {"deltaX": pixels, "deltaY": 0} if side else {"deltaX": 0, "deltaY": pixels}
    act(run, {"type": "wheel", "id": "wheel",
              "actions": [{"type": "scroll", **point(run, [number]), **turned}]})


def reopen(run: Run) -> None:
    run.session("DELETE", "")
    time.sleep(1)
    run.open_window()


def pick(run: Run, file: Path) -> None:
    if "runtime" not in run.state:
        raise Refused("the application is not running: start it first")
    if not file.is_file():
        raise Refused(f"no such file: {file}")
    shutil.copyfile(file, Path(run.state["runtime"]) / "home" / PICKED)


def mounts_in(folder: Path) -> list[str]:
    listed = subprocess.run(["findmnt", "-rno", "TARGET"], capture_output=True, text=True, check=True)
    return [target for target in listed.stdout.splitlines() if target.startswith(f"{folder}/")]


def remove(runtime: Path) -> None:
    """Removes the run's home. The bus's services mount folders in it: each is unmounted
    first, and nothing is deleted through one that stays."""
    for _ in range(20):
        for mounted in mounts_in(runtime):
            subprocess.run(["fusermount3", "-u", "-z", mounted], check=False, capture_output=True)
        if not mounts_in(runtime):
            shutil.rmtree(runtime, ignore_errors=True)
        if not runtime.exists():
            return
        time.sleep(0.25)
    raise Refused(f"{runtime} is still in use: it is left there")


def stop(run: Run) -> None:
    ask_agent(run, {"do": "stop"}, missing_is_fine=True)
    if "session" in run.state:
        try:
            run.session("DELETE", "")
        except (Refused, OSError):
            pass  # A window already gone is what is asked.
    if "driver" in run.state:
        try:
            os.killpg(run.state["driver"], signal.SIGTERM)
        except ProcessLookupError:
            pass
    if "runtime" in run.state:
        remove(Path(run.state["runtime"]))
    run.state = {"pictures": run.state.get("pictures", 0)}
    run.save()


# The AI agent: the application's own bridge, kept open between two commands.

def agent_command(command: str, app: str) -> list[str]:
    """The program and arguments of the command the settings show; the reviewed build alone."""
    words = shlex.split(command)
    if not words or Path(words[0]).resolve() != Path(app):
        raise Refused(f"the command starts {words[:1]}, not the application under review: {app}")
    return words


def connect_agent(run: Run, command: str) -> str:
    words = agent_command(command, run.state["app"])
    environment = isolated_environment(Path(run.state["runtime"]), run.state["language"])
    channel = Path(run.state["runtime"]) / "tester.sock"
    ask_agent(run, {"do": "stop"}, missing_is_fine=True)
    channel.unlink(missing_ok=True)
    subprocess.Popen(
        [sys.executable, __file__, str(run.folder), "agent-keeper", json.dumps(words)],
        env=environment, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
        stderr=(run.folder / "agent.log").open("w", encoding="utf-8"), start_new_session=True,
    )
    for _ in range(50):
        if channel.exists():
            return ask_agent(run, {"do": "answer"})
        time.sleep(0.1)
    raise Refused(f"the agent did not start: {run.folder / 'agent.log'}")


def ask_agent(run: Run, question: dict, missing_is_fine: bool = False) -> str:
    try:
        with socket.socket(socket.AF_UNIX) as channel:
            channel.connect(str(Path(run.state.get("runtime", "/nonexistent")) / "tester.sock"))
            channel.sendall(json.dumps(question).encode() + b"\n")
            return channel.makefile().read()
    except OSError:
        if missing_is_fine:
            return ""
        raise Refused("no agent is connected: agent connect <command> first") from None


def keep_agent(run: Run, words: list[str]) -> None:
    """Holds the bridge open, and gives the last answer once it is there: a request the
    window asks the owner about answers only after they did."""
    bridge = subprocess.Popen(
        words, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=sys.stderr, text=True
    )
    answered, last, sent = threading.Condition(), {}, 0

    def listen() -> None:
        for line in bridge.stdout:
            message = json.loads(line)
            if "id" in message:
                with answered:
                    last[message["id"]] = message
                    answered.notify_all()
        with answered:
            last["ended"] = True
            answered.notify_all()

    def send(method: str, params: dict) -> None:
        nonlocal sent
        sent += 1
        message = {"jsonrpc": "2.0", "id": sent, "method": method, "params": params}
        bridge.stdin.write(json.dumps(message) + "\n")
        bridge.stdin.flush()

    def answer() -> str:
        with answered:
            answered.wait_for(lambda: sent in last or "ended" in last, timeout=8)
            if sent in last:
                message = last[sent]
                return json.dumps(message.get("result", message.get("error")), ensure_ascii=False)
        if "ended" in last:
            return "the connection ended"
        return "no answer yet: the window may be asking something; look, then: agent answer"

    threading.Thread(target=listen, daemon=True).start()
    send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": {"name": "usage-review", "version": "1"}})
    server = socket.socket(socket.AF_UNIX)
    server.bind(str(Path(run.state["runtime"]) / "tester.sock"))
    server.listen()
    initialized = False
    while True:
        channel, _ = server.accept()
        with channel:
            question = json.loads(channel.makefile().readline())
            if question["do"] == "stop":
                bridge.terminate()
                return
            if question["do"] != "answer":
                try:
                    if not initialized:
                        bridge.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
                        initialized = True
                    send(question["do"], question["params"])
                except OSError:
                    pass  # The answer says that the connection ended.
            channel.sendall(answer().encode())


# The report.

def titles(text: str) -> list[str]:
    """A document's second-level headings, in order: the journeys, or the window's screens."""
    return re.findall(r"^## (.+)$", text, re.M)


def tools_offered(folder: Path) -> list[str]:
    """The tools the application offered the agents of the review's runs."""
    lists = [json.loads(kept.read_text(encoding="utf-8")) for kept in sorted(folder.glob(f"*/{TOOLS}"))]
    return sorted({name for names in lists for name in names})


def tour_problems(tour: str, wanted: list[str]) -> list[str]:
    """What the tour's lines leave out: each screen and tool has one, and says how it went."""
    told = dict(re.findall(r"^- ([\w-]+): (.+)$", tour, re.M))
    problems = [f"not in the tour: {name}" for name in wanted if name not in told]
    return problems + [
        f"tour line without `done`, `problem — what` or `not tried — why`: {name}"
        for name, how in told.items()
        if not re.match(r"done\b|(problem|not tried) — \S", how)
    ]


def report_problems(report: str, titles: list[str], folder: Path) -> list[str]:
    """What keeps the report from being read as a whole review."""
    parts = dict(re.findall(r"^## (.+?)\n(.*?)(?=^## |\Z)", report, re.M | re.S))
    problems = []
    for title in titles:
        ending = re.search(r"^Finished: (yes|no)\b[ —:-]*(.*)$", parts.get(title, ""), re.M)
        if title not in parts:
            problems.append(f"journey missing: {title}")
        elif not ending:
            problems.append(f"journey without its `Finished: yes` or `Finished: no — why`: {title}")
        elif ending[1] == "no" and not ending[2].strip():
            problems.append(f"journey not finished, with no reason: {title}")
    for name in ("Findings", "Leads on ergonomics", "Not covered", "Cost"):
        if not parts.get(name, "").strip():
            problems.append(f"section missing or empty: {name}")
    if len(re.findall(r"^- ", parts.get("Leads on ergonomics", ""), re.M)) > 5:
        problems.append("more than five leads on ergonomics: keep the five that matter")
    for line in re.findall(r"^- .+$", parts.get("Findings", ""), re.M):
        pictures = re.findall(r"[\w./-]+\.png", line)
        if not pictures:
            problems.append(f"finding without a picture: {line}")
        problems += [f"no such picture: {p}" for p in pictures if not (folder / p).is_file()]
    return problems


def whole_tour(folder: Path) -> list[str]:
    tools = tools_offered(folder)
    if not tools:
        raise Refused("no run asked for the agent's tools: `agent tools`, once connected")
    return titles(SCREENS.read_text(encoding="utf-8")) + tools


def check(run: Run, report: Path, tour: str | None) -> None:
    text = report.read_text(encoding="utf-8")
    problems = report_problems(text, titles(JOURNEYS.read_text(encoding="utf-8")), run.folder)
    if tour:
        wanted = whole_tour(run.folder) if tour == "all" else [name.strip() for name in tour.split(",")]
        lines = re.search(r"^## Tour\n(.*?)(?=^## |\Z)", text, re.M | re.S)
        problems += tour_problems(lines[1] if lines else "", wanted)
    if problems:
        raise Refused("the review is not complete\n" + "\n".join(problems))


def arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("run", type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    first = commands.add_parser("start")
    first.add_argument("--app", type=Path, required=True)
    first.add_argument("--lang", choices=LANGUAGES, default="fr")
    for name in ("look", "reopen", "stop", "tour"):
        commands.add_parser(name)
    commands.add_parser("click").add_argument("where", nargs="+")
    commands.add_parser("hover").add_argument("number")
    commands.add_parser("type").add_argument("text")
    commands.add_parser("key").add_argument("name", choices=KEYS)
    for name in ("fill", "choose"):
        field = commands.add_parser(name)
        field.add_argument("number")
        field.add_argument("text")
    wheel = commands.add_parser("scroll")
    wheel.add_argument("number")
    wheel.add_argument("pixels", type=int)
    wheel.add_argument("--side", action="store_true")
    size = commands.add_parser("window")
    size.add_argument("width", type=int)
    size.add_argument("height", type=int)
    commands.add_parser("pick").add_argument("file", type=Path)
    agent = commands.add_parser("agent")
    agent.add_argument("do", choices=["connect", "tools", "call", "answer"])
    agent.add_argument("words", nargs="*")
    commands.add_parser("agent-keeper").add_argument("words")
    whole = commands.add_parser("check")
    whole.add_argument("report", type=Path)
    whole.add_argument("--tour")
    return parser.parse_args()


def agent_told(run: Run, do: str, words: list[str]) -> str:
    if do == "connect":
        return connect_agent(run, " ".join(words))
    if do == "tools":
        offered = ask_agent(run, {"do": "tools/list", "params": {}})
        if offered.startswith("{") and "tools" in (told := json.loads(offered)):
            names = [tool["name"] for tool in told["tools"]]
            (run.folder / TOOLS).write_text(json.dumps(names), encoding="utf-8")
        return offered
    if do == "answer":
        return ask_agent(run, {"do": "answer"})
    if not words:
        raise Refused("agent call <tool> [<json>]")
    given = json.loads(words[1]) if len(words) > 1 else {}
    return ask_agent(run, {"do": "tools/call", "params": {"name": words[0], "arguments": given}})


def main() -> int:
    told = arguments()
    run = Run(told.run.resolve())
    actions = {
        "start": lambda: start(run, told.app, told.lang),
        "look": lambda: look(run),
        "click": lambda: click(run, told.where),
        "hover": lambda: mouse(run, [told.number], []),
        "type": lambda: press_keys(run, told.text),
        "key": lambda: press_keys(run, KEYS[told.name]),
        "fill": lambda: fill(run, told.number, told.text),
        "choose": lambda: choose(run, told.number, told.text),
        "scroll": lambda: scroll(run, told.number, told.pixels, told.side),
        "window": lambda: run.resize(told.width, told.height),
        "reopen": lambda: reopen(run),
        "pick": lambda: pick(run, told.file),
        "agent": lambda: agent_told(run, told.do, told.words),
        "agent-keeper": lambda: keep_agent(run, json.loads(told.words)),
        "stop": lambda: stop(run),
        "tour": lambda: "\n".join(whole_tour(run.folder)),
        "check": lambda: check(run, told.report, told.tour),
    }
    try:
        print(actions[told.command]() or "done")
    except Refused as refusal:
        print(f"refused: {refusal}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    import usage_log

    usage_log.start()
    sys.exit(main())
