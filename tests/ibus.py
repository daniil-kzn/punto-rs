"""Run only under tests/ibus.sh with a private IBus daemon."""
import os
import time
import gi

gi.require_version("IBus", "1.0")
from gi.repository import GLib, IBus, Gio
from pathlib import Path

if os.environ.get("IBUS_ADDRESS") != "unix:path=" + os.environ["HOME"] + "/ibus":
    raise RuntimeError("Run via tests/ibus.sh")
IBus.init()
bus = IBus.Bus()
assert bus.is_connected()
ctx = bus.create_input_context("punto-rs-test")
commits = []
previews = []
styles = []
# Hold the GI wrappers until IBus finishes dispatching each floating IBusText.
messages = []


def committed(_, text):
    messages.append(text)
    commits.append(text.get_text())


def previewed(_, text, pos, visible):
    messages.append(text)
    previews.append(text.get_text() if visible else "")
    if visible and text.get_text():
        attrs = text.get_attributes()
        attr = attrs.get(0) if attrs else None
        styles.append((attr.get_attr_type(), attr.get_value(), attr.get_start_index(),
                       attr.get_end_index(), len(text.get_text())) if attr else None)


ctx.connect("commit-text", committed)
ctx.connect("update-preedit-text", previewed)
ctx.set_capabilities(int(IBus.Capabilite.PREEDIT_TEXT | IBus.Capabilite.FOCUS))
ctx.focus_in()

def pump():
    end = time.monotonic() + 0.05
    loop = GLib.MainContext.default()
    while time.monotonic() < end:
        loop.iteration(False)
        time.sleep(0.001)
    messages.clear()

def type_key(c):
    handled = ctx.process_key_event(ord(c), 0, 0)
    pump()
    return handled

for _ in range(50):
    pump()
    if bus.set_global_engine("punto-rs"):
        break
else:
    raise RuntimeError("IBus engine not available")
pump()
assert ctx.get_engine().get_name() == "punto-rs"
session = Gio.bus_get_sync(Gio.BusType.SESSION)
indicator = Gio.DBusActionGroup.get(session, "io.github.puntors.Engine", "/io/github/puntors/Engine")
indicator.list_actions()

def expect_status(active, paused, language):
    for _ in range(20):
        pump()
        state = indicator.get_action_state("status")
        if state and state.unpack() == (active, paused, language):
            return
    raise AssertionError((active, paused, language, state))

expect_status(True, False, "EN")
indicator.activate_action("russian", None)
expect_status(True, False, "RU")
# Slash commands must reach the client immediately, even in RU.
ctx.set_content_type(0, 0)
pump()
for token in ["/plan ", "/help ", "/tmp/test.txt "]:
    for ch in token:
        assert not type_key(ch), token
assert not commits and not any(previews)
expect_status(True, False, "RU")
for ch in "/p":
    assert not type_key(ch)
for _ in range(2):
    assert not ctx.process_key_event(0xff08, 0, 0)
for ch in "ghbdtn/ ":
    assert type_key(ch)
assert commits == ["привет. "], commits
for token in ["@login", "#issue", "$HOME", "~/docs", "../src", "https://git.test", "a@b.org", "foo::bar"]:
    for ch in token:
        assert type_key(ch)
    assert previews[-1] == token, (token, previews[-1])
    assert type_key(" ")
    assert commits[-1] == token + " "
    expect_status(True, False, "RU")
# Deleting the technical prefix restores regular Russian input.
for ch in "@a":
    assert type_key(ch)
for _ in range(2):
    assert ctx.process_key_event(0xff08, 0, 0)
for ch in "k.lb/ ":
    assert type_key(ch)
assert commits[-1] == "люди. "
commits.clear()
previews.clear()
ctx.set_content_type(8, 0)
pump()
for ch in "/plan @login #issue $HOME ":
    assert not type_key(ch)
assert not commits and not any(previews)
ctx.set_content_type(0, 0)
pump()
assert type_key("a") and previews[-1] == "ф"
ctx.reset()
pump()
indicator.activate_action("english", None)
expect_status(True, False, "EN")
indicator.activate_action("toggle-layout", None)
expect_status(True, False, "RU")
indicator.activate_action("toggle-layout", None)
expect_status(True, False, "EN")
ctx.set_content_type(0, 0)
pump()
for key in "ghbdtn":
    assert type_key(key)
assert previews[-1] == "привет", previews
ctx.focus_out()
pump()
assert not commits, commits
ctx.focus_in()
pump()
assert type_key("a")
assert previews[-1] == "a"
for purpose, hints in [(8,0),(9,0),(10,0),(0,1<<11),(0,1<<12),(0,1<<13),(5,1<<11),(5,1<<12),(5,1<<13),(6,0)]:
    ctx.set_content_type(purpose, hints)
    pump()
    assert not type_key("x")
    assert not commits and not any(previews[-1:])
ctx.set_content_type(0, 0)
pump()
for key in "ghbdtn hello ":
    assert type_key(key)
assert commits == ["привет ", "hello "], commits
for key, state in [(0xffe9, 0), (0xffe1, 8), (0xffe1, (1 << 30) | 9), (0xffe9, (1 << 30) | 8)]:
    ctx.process_key_event(key, 0, state)
    pump()
assert type_key("a")
assert previews[-1] == "ф", previews
assert bus.get_global_engine().get_name() == "punto-rs"
expect_status(True, False, "RU")
ctx.focus_out()
pump()
ctx.focus_in()
pump()
indicator.activate_action("pause", None)
expect_status(True, True, "RU")
assert not type_key("x")
assert ctx.process_key_event(0xffc6, 0, 0)
expect_status(True, False, "RU")
assert ctx.process_key_event(0xffc5, 0, 0)
expect_status(True, False, "EN")
# Chrome can change only the PRIVATE hint when switching windows.
# No private input may reach preedit or affect the next public query.
private = int(IBus.InputHints.PRIVATE)
for purpose in (IBus.InputPurpose.FREE_FORM, IBus.InputPurpose.URL):
    before = len(commits)
    ctx.set_content_type(purpose, private)
    pump()
    preview_count = len(previews)
    for key in "ghbdtn ":
        assert not type_key(key)
    assert len(previews) == preview_count and len(commits) == before
    expect_status(True, False, "EN")

    ctx.set_content_type(purpose, 0)
    pump()
    for key in "ghbdtn ":
        assert type_key(key)
    assert commits[before:] == ["привет "]
    expect_status(True, False, "RU")
    assert ctx.process_key_event(0xffc5, 0, 0)
    expect_status(True, False, "EN")

    assert type_key("g")
    ctx.set_content_type(purpose, private)
    pump()
    assert not previews[-1] and not type_key(" ")
    assert len(commits) == before + 1

ctx.set_content_type(5, 0)
pump()
for key in "ghbdtn":
    assert type_key(key)
assert previews[-1] == "ghbdtn"
assert type_key(" ")
assert commits[-1] == "привет "
expect_status(True, False, "RU")
for keys, expected in [("vbh", "мир"), ("vj;yj", "можно"), ("[jxe", "хочу")]:
    for key in keys:
        assert type_key(key)
    assert previews[-1] == expected, previews
    assert type_key(" ")
    assert commits[-1] == expected + " "
# A new address starts in EN with a fresh selection.
assert ctx.process_key_event(0xffc5, 0, 0)
ctx.reset()
pump()
for key in "ghbdtn":
    assert type_key(key)
assert not type_key(".")
assert commits[-1] == "ghbdtn"
for key in "com ":
    assert not type_key(key)
ctx.set_content_type(0, 0)
pump()
expect_status(True, False, "EN")
settings = Path(os.environ["PUNTO_CONFIG"])
assert settings.parent == Path(os.environ["HOME"])
tmp = settings.with_suffix(".tmp")
# Reload the recognition options without restarting the engine.
tmp.write_text("min_length 8\nsensitivity low\nngrams off\n")
tmp.replace(settings)
for _ in range(6):
    pump()
for key in "GHBDTN, ":
    assert type_key(key)
assert commits[-1] == "GHBDTN, ", commits
expect_status(True, False, "EN")
tmp.write_text("min_length 3\nsensitivity normal\nngrams on\n")
tmp.replace(settings)
for _ in range(6):
    pump()
for key in "GHBDTN, ":
    assert type_key(key)
assert commits[-1] == "ПРИВЕТ, ", commits
expect_status(True, False, "RU")
for key in "hello. ":
    assert type_key(key)
assert commits[-1] == "hello. ", commits
expect_status(True, False, "EN")
before = len(commits)
for purpose, hints in [(8, 0), (9, 0), (0, 1 << 11), (0, 1 << 12)]:
    ctx.set_content_type(purpose, hints)
    pump()
    for key in "ghbdtn ":
        assert not type_key(key)
    assert len(commits) == before and not any(previews[-1:])
    expect_status(True, False, "EN")
ctx.set_content_type(0, 0)
pump()
# The real settings app is not on this isolated bus. Capture suggestions
# directly, without exposing input in status or writing any learned rule.
def cancel_helo():
    for ch in "helo":
        assert type_key(ch)
    assert ctx.process_key_event(0xff1b,0,0)
    assert type_key(" ")
    assert commits[-1] == "helo "

for _ in range(3):
    cancel_helo()
offers = []
actions = Gio.SimpleActionGroup()
offer = Gio.SimpleAction.new("suggest", GLib.VariantType.new("(sb)"))
offer.connect("activate", lambda _, value: offers.append(value.unpack()))
actions.add_action(offer)
session.export_action_group("/io/github/puntors/Settings", actions)
Gio.bus_own_name_on_connection(session, "io.github.puntors.Settings", Gio.BusNameOwnerFlags.NONE)
pump()
offer.set_enabled(False)
pump()
cancel_helo()
assert not offers
offer.set_enabled(True)
pump()
cancel_helo()
assert offers == [("helo", False)], offers
offers.clear()
indicator.activate_action("clear-learning", None)
pump()
for purpose, hints in [(8,0),(9,0),(0,1<<11),(0,1<<12)]:
    ctx.set_content_type(purpose, hints)
    pump()
    for _ in range(3):
        for c in "helo":
            assert not ctx.process_key_event(ord(c),0,0)
        assert not ctx.process_key_event(0xff1b,0,0)
        assert not ctx.process_key_event(32,0,0)
assert not offers

# Opting in enables correction, never learning or protected fields.
tmp.write_text("private_fields on\n")
tmp.replace(settings)
for _ in range(6):
    pump()
for purpose, extra in [(8, 0), (9, 0), (6, 0), (10, 0), (10, 2), (0, 1 << 12),
                       (5, 1 << 12), (0, 1 << 13), (0, 1 << 31)]:
    ctx.set_content_type(purpose, private | extra)
    pump()
    assert not type_key("g")
    assert not ctx.process_key_event(0xffc5, 0, 0)
    expect_status(True, False, "EN")

for purpose in (IBus.InputPurpose.URL, IBus.InputPurpose.FREE_FORM):
    ctx.set_content_type(purpose, private)
    pump()
    if purpose == IBus.InputPurpose.URL:
        # A navigation key must not clear preedit or replace the suggestion.
        for key in (0xff0d, 0xff8d, 0xff52, 0xff54, 0xff09, 0xfe20, 0xff1b):
            for c in "git":
                assert type_key(c)
            assert previews[-1] == "git"
            counts = len(commits), len(previews)
            assert not ctx.process_key_event(key, 0, 0)
            pump()
            assert (len(commits), len(previews)) == counts
    for c in "ghbdtn ":
        assert type_key(c)
    assert commits[-1] == "привет "
    expect_status(True, False, "RU")
    assert ctx.process_key_event(0xffc5, 0, 0)
    expect_status(True, False, "EN")

for c in "helo ":
    assert type_key(c)
assert commits[-1] == "hello "
for _ in range(3):
    for c in "helo":
        assert type_key(c)
    assert ctx.process_key_event(0xff1b, 0, 0)
    assert type_key(" ")
    assert commits[-1] == "helo "
assert not offers
assert settings.read_text() == "private_fields on\n"
# Reload without a content change must clear the old preedit.
assert type_key("g")
assert previews[-1]
tmp.write_text("private_fields off\n")
tmp.replace(settings)
for _ in range(6):
    pump()
assert not type_key("h")
assert previews[-1] == ""
tmp.write_text("private_fields on\n")
tmp.replace(settings)
for _ in range(6):
    pump()
# Do not carry private preedit into an ordinary field. The first public
# learning offer below must still require three fresh corrections.
assert type_key("g")
ctx.set_content_type(5,0)
pump()
for c in "helo ":
    assert type_key(c)
assert commits[-1] == "helo "
ctx.set_content_type(0,0)
pump()
for c in "helo ":
    assert type_key(c)
assert commits[-1] == "hello "
for i in range(3):
    cancel_helo()
    assert offers == ([] if i < 2 else [("helo", False)]), offers
assert "helo" not in settings.read_text()
tmp.write_text("mode original\n")
tmp.replace(settings)
for _ in range(6):
    pump()
assert type_key("f")
assert type_key(" ")
assert commits[-1] == "а "
assert ctx.process_key_event(0xffc5,0,0)
expect_status(True, False, "EN")
tmp.write_text("pause F10\nkeep ghbdtn\n")
tmp.replace(settings)
for _ in range(6):
    pump()
assert not ctx.process_key_event(0xffc6, 0, 0)
assert ctx.process_key_event(0xffc7, 0, 0)
expect_status(True, True, "EN")
ctx.set_content_type(8, 0)
pump()
assert not ctx.process_key_event(0xffc7, 0, 0)
expect_status(True, True, "EN")
ctx.set_content_type(0, 0)
pump()
assert ctx.process_key_event(0xffc7, 0, 0)
expect_status(True, False, "EN")
for key in "ghbdtn ":
    assert type_key(key)
assert commits[-1] == "ghbdtn ", commits

# A client that confirms surrounding text can render ordinary committed
# characters. Test replacement in Unicode character offsets, not bytes.
tmp.write_text("mode enhanced\n")
tmp.replace(settings)
for _ in range(6):
    pump()
ctx.reset()
ctx.set_content_type(0, 0)
ctx.set_capabilities(int(IBus.Capabilite.PREEDIT_TEXT | IBus.Capabilite.FOCUS |
                         IBus.Capabilite.SURROUNDING_TEXT))
pump()
edits = []
ctx.connect("delete-surrounding-text", lambda _, offset, count: edits.append((offset, count)))

def surrounding(value, selection=0):
    text = IBus.Text.new_from_string(value)
    messages.append(text)
    ctx.set_surrounding_text(text, len(value), len(value)-selection)
    pump()

def direct_key(key, value):
    before = len(commits)
    deleted = len(edits)
    assert ctx.process_key_event(key, 0, 0)
    pump()
    assert len(previews) == initial, (key, previews[initial:])
    for offset, count in edits[deleted:]:
        assert offset == -count and count <= len(value)
        value = value[:-count]
    value += "".join(commits[before:])
    surrounding(value)
    return value

value = "тест 🙂 "
surrounding(value)
initial = len(previews)
for ch in "ghbdtn":
    value = direct_key(ord(ch), value)
assert value == "тест 🙂 привет", value
value = direct_key(0xff08, value)
value = direct_key(ord("n"), value)
value = direct_key(32, value)
assert value == "тест 🙂 привет ", value
expect_status(True, False, "RU")
for ch in "vbh ":
    value = direct_key(ord(ch), value)
assert value == "тест 🙂 привет мир ", value
# Selection and an unrelated replacement must not delete existing text.
value = direct_key(ord("g"), value)
surrounding(value, 1)
counts = len(commits), len(edits)
assert not type_key(" ")
assert counts == (len(commits), len(edits))
ctx.reset()
pump()
surrounding("test ")
initial = len(previews)
direct_key(ord("g"), "test ")
surrounding("test X")
counts = len(commits), len(edits)
assert not type_key(" ")
assert counts == (len(commits), len(edits))
ctx.set_content_type(8, 0)
pump()
surrounding("private ")
assert not type_key("a")
assert counts == (len(commits), len(edits))
print("Verified direct input and safe fallback passed")

ctx.focus_out()
pump()
assert styles
for style in styles:
    assert style and style[:4] == (IBus.AttrType.UNDERLINE, IBus.AttrUnderline.NONE, 0, style[4]), style
print("IBus: private fields, focus, preedit and RU/EN passed")
