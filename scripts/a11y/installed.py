"""Keyboard-only release smoke check through AT-SPI and real Orca speech logs."""

from pathlib import Path
import subprocess
import time
import sys

import pyatspi as spi
from gi.repository import GLib


if not Path("/.dockerenv").exists() or any(
    int(path.read_text(), 16) & 9 == 1 for path in Path("/sys/class/net").glob("*/flags")
):
    raise RuntimeError("Use the disposable offline container described in ACCESSIBILITY_1_0.md")


def command(*args):
    return subprocess.run(["xdotool", *args], text=True, capture_output=True, timeout=12, check=True)


def keys(*sequence):
    for key in sequence:
        command("key", "--clearmodifiers", key)
        time.sleep(0.4)


def type_text(text):
    command("type", "--delay", "65", text)
    time.sleep(0.4)


def nodes(item):
    if item is not None:
        yield item
        for child in item:
            yield from nodes(child)


def text(item):
    if item.name:
        return item.name
    try:
        return item.queryText().getText(0, -1)
    except NotImplementedError:
        return ""


def expect(role, name, *states):
    # Dynamic panels may detach old nodes during a traversal. Never repeat a key.
    deadline = time.monotonic() + 7
    while time.monotonic() < deadline:
        try:
            for item in nodes(spi.Registry.getDesktop(0)):
                if item.getRoleName() != role or not text(item).startswith(name):
                    continue
                if all(item.getState().contains(state) for state in states):
                    print("AT-SPI", role, name, *states)
                    return item
        except GLib.Error:
            pass
        time.sleep(0.2)
    raise AssertionError(f"Missing {role} {name} {states}")


def speech():
    # Read after Orca exits so the last, sometimes buffered utterance is complete.
    lines = Path("reader.log").read_text(errors="replace").splitlines()
    return "\n".join(line.split("SPEECH OUTPUT: ")[1] for line in lines if "SPEECH OUTPUT: " in line)


error = "Could not reach the provider"


def exercise():
    focused = spi.STATE_FOCUSED
    win = command("search", "--sync", "--onlyvisible", "--name", "^UAW$").stdout.splitlines()[0]
    command("windowfocus", win)
    expect("entry", "Message")
    expect("push button", "Connect a provider")
    keys("ctrl+n")
    expect("entry", "Message", focused)
    keys("Tab")
    expect("push button", "Attach files", focused)
    keys("shift+Tab", "ctrl+comma")
    expect("dialog", "Settings")
    expect("push button", "Close settings", focused)
    keys(*(["Tab"] * 6), "space")
    expect("toggle button", "Updates", focused, spi.STATE_PRESSED)
    expect("landmark", "Software updates")
    expect("heading", "UAW 1.0.0-rc.")
    expect("heading", "Update checks are off")
    expect("heading", "Find your data")
    keys("Tab")
    guidance = expect("landmark", "Update checks are off", focused)
    assert "Use a verified installer" in guidance.description
    time.sleep(1)
    keys("Escape")
    expect("entry", "Message", focused)

    # The Ollama preset uses localhost. No provider is listening in this container.
    keys("ctrl+comma", "Tab", "Tab", "space", *(["Tab"] * 5))
    expect("push button", "Add account", focused)
    keys("Return")
    expect("combo box", "Provider Anthropic", focused)
    keys("Down", "Down", "Tab")
    expect("entry", "Account name", focused)
    expect("combo box", "Provider Ollama")
    time.sleep(0.8)
    type_text("Local")
    keys("Tab", "Tab", "Tab")
    time.sleep(0.8)
    type_text("probe")
    keys("Tab", "Tab")
    expect("push button", "Save account", focused)
    keys("Return")
    expect("push button", "Add account", focused)
    keys("Escape")
    expect("entry", "Message", focused)
    expect("paragraph", "Ollama · http://localhost:11434/v1")
    time.sleep(0.8)
    type_text("Demo")
    keys("Return")
    expect("status bar", "Reply failed")
    expect("paragraph", error)
    expect("entry", "Message", focused)
    time.sleep(6)
    keys("shift+Tab", "shift+Tab")
    retry = expect("push button", "Retry response", focused)
    assert error in retry.description
    time.sleep(2)



def check_output():
    output = speech()
    # Retry is reached with two Shift+Tab presses after submitting the message.
    after_send = output.rsplit("'return ", 1)[-1]
    announced = error in after_send.split("'left shift ", 1)[0]
    required = [
        "Message entry",
        "Attach files",
        "Settings dialog",
        "Updates toggle",
        "Update checks are off",
        "Use a verified installer",
        "Ollama",
        "Retry response",
        error,
    ]
    for phrase in required:
        print("Orca", phrase, "spoken" if phrase in output else "missing")
    print("Automatic failure announcement", "spoken" if announced else "missing")
    missing = [phrase for phrase in required if phrase not in output]
    if missing:
        raise AssertionError(f"Missing Orca output: {missing}")


if __name__ == "__main__":
    if sys.argv[1:] == ["--speech"]:
        check_output()
    else:
        exercise()
