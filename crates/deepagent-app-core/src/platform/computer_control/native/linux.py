"""One bounded AT-SPI request. Embedded by AppCore, never read from the workspace."""
import hashlib
import json
import os
import sys

# The host uses /usr/bin/python3 -I -S. Never import from user sites, cwd or PYTHONPATH.
sys.path.extend(["/usr/lib/python3/dist-packages",
                 f"/usr/lib/python3.{sys.version_info.minor}/site-packages",
                 f"/usr/lib64/python3.{sys.version_info.minor}/site-packages"])
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


def identity(node):
    return node.app.bus_name + node.path


def digest(*values):
    return hashlib.sha256(json.dumps(values).encode()).hexdigest()


def children(node, limit):
    for i in range(min(node.get_child_count(), limit)):
        try:
            child = node.get_child_at_index(i)
            if child:
                yield child
        except GLib.Error:
            continue


def own_process(pid, host):
    if pid <= 1 or pid in (host, os.getpid()):
        return False
    try:
        with open(f"/proc/{pid}/status", encoding="utf8", errors="replace") as status:
            return next(line.split()[1:] for line in status if line.startswith("Uid:")) == [str(os.getuid())] * 4
    except (OSError, StopIteration):
        return False


def windows(desktop, request):
    for app in children(desktop, 256):
        try:
            pid = app.get_process_id()
            if not own_process(pid, request["host"]):
                continue
            if request.get("pid") and pid != request["pid"]:
                continue
            for window in children(app, 64):
                if window.get_role() not in (Atspi.Role.FRAME, Atspi.Role.DIALOG, Atspi.Role.WINDOW):
                    continue
                if not window.get_state_set().contains(Atspi.StateType.SHOWING):
                    continue
                title = (window.get_name() or "")[:512]
                wid = int(digest(pid, identity(window))[:13], 16)
                yield window, dict(pid=pid, window_id=wid, title=title)
        except GLib.Error:
            continue


def walk(node, budget, depth=0):
    if not budget[0] or depth > 14:
        return
    budget[0] -= 1
    role = node.get_role()
    if role == Atspi.Role.PASSWORD_TEXT:
        return
    state = node.get_state_set()
    if state.contains(Atspi.StateType.SHOWING):
        name = (node.get_name() or "")[:160]
        token = digest(identity(node), int(role), name)[:32]
        info = dict(element_token=token, role=node.get_role_name(), name=name,
                    focused=state.contains(Atspi.StateType.FOCUSED))
        if "Text" in node.get_interfaces():
            info["text"] = Atspi.Text.get_text(node, 0, min(256, node.get_character_count()))
        yield node, info
    for child in children(node, budget[0]):
        if not budget[0]:
            break
        yield from walk(child, budget, depth + 1)


def refused():
    return dict(effect="refused", code="background_unavailable", route="atspi")


def background(node, req):
    interfaces = node.get_interfaces()
    if req["action"] == "click" and "Action" in interfaces:
        for i in range(min(node.get_n_actions(), 16)):
            if node.get_action_name(i).lower() in ("click", "press", "activate", "toggle"):
                node.do_action(i)
                break
        else:
            return refused()
    elif req["action"] == "type" and "EditableText" in interfaces and "Text" in interfaces:
        offset = node.get_caret_offset()
        if offset < 0 or not node.get_state_set().contains(Atspi.StateType.EDITABLE):
            return refused()
        text = req["text"]
        node.insert_text(offset, text, len(text.encode("utf-8")))
    else:
        return refused()
    # A transport acknowledgment is not proof of an application-level effect.
    return dict(effect="unverifiable", route="atspi")


def foreground(node, window, req):
    from Xlib import X, XK, display
    from Xlib.ext import xtest
    d = display.Display()
    if not d.has_extension("XTEST"):
        raise ValueError("XTEST unavailable")
    focus = d.get_input_focus().focus
    root = d.screen().root
    # The active client, its process, title and the AT-SPI window must all agree.
    if not hasattr(focus, "get_full_property") or not window.get_state_set().contains(Atspi.StateType.ACTIVE):
        raise ValueError("not active")
    owner = focus.get_full_property(d.intern_atom("_NET_WM_PID"), X.AnyPropertyType)
    title = focus.get_full_property(d.intern_atom("_NET_WM_NAME"), X.AnyPropertyType)
    name = title.value.decode("utf8") if title else focus.get_wm_name()
    if not owner or list(owner.value) != [req["pid"]] or name != window.get_name():
        raise ValueError("focus mismatch")
    if req["action"] == "key":
        keys = {"enter": "Return", "return": "Return", "tab": "Tab", "escape": "Escape",
                "space": "space", "backspace": "BackSpace", "delete": "Delete",
                "left": "Left", "right": "Right", "up": "Up", "down": "Down"}
        code = d.keysym_to_keycode(XK.string_to_keysym(keys[req["key"].lower()]))
        if not code or not node.get_state_set().contains(Atspi.StateType.FOCUSED):
            raise ValueError("invalid key target")
        events = [(X.KeyPress, code), (X.KeyRelease, code)]
    elif req["action"] in ("click", "scroll"):
        rect = node.get_extents(Atspi.CoordType.SCREEN)
        x, y = rect.x + rect.width // 2, rect.y + rect.height // 2
        if min(rect.width, rect.height) < 1 or not window.contains(x, y, Atspi.CoordType.SCREEN):
            raise ValueError("offscreen target")
        # Translate through any window-manager frame. Reject occlusion by another client.
        child = root.translate_coords(root, x, y).child
        for _ in range(12):
            if child == focus:
                break
            if not child:
                raise ValueError("occluded")
            child = child.translate_coords(root, x, y).child
        else:
            raise ValueError("target unavailable")
        button, count = 1, 1
        if req["action"] == "scroll":
            button = {"up": 4, "down": 5, "left": 6, "right": 7}[req["direction"]]
            count = req.get("amount") or 3
            if not 1 <= count <= 50:
                raise ValueError("bad count")
        events = [(X.ButtonPress, button), (X.ButtonRelease, button)] * count
    else:
        raise ValueError("unsupported foreground action")
    # Keep the focus check and the XTEST event pair together on the server.
    d.grab_server()
    try:
        if d.get_input_focus().focus != focus or root.query_pointer().mask & (
                X.ShiftMask | X.ControlMask | X.Mod1Mask | X.Mod4Mask | X.Button1Mask):
            raise ValueError("focus changed or modifier held")
        if req["action"] != "key":
            xtest.fake_input(d, X.MotionNotify, x=x, y=y, root=root)
        for kind, detail in events:
            xtest.fake_input(d, kind, detail)
    finally:
        d.ungrab_server()
        d.sync()
        d.close()
    return dict(effect="unverifiable", route="x11_xtest")


def run(req):
    wayland = bool(os.getenv("WAYLAND_DISPLAY")) or os.getenv("XDG_SESSION_TYPE", "").lower() == "wayland"
    if not wayland and (not os.getenv("DISPLAY", "").startswith(":") or os.getenv("XDG_SESSION_TYPE", "x11").lower() not in ("", "x11")):
        raise ValueError("local desktop required")
    if Atspi.init() != 0:
        raise ValueError("AT-SPI unavailable")
    Atspi.set_timeout(700, 1200)
    desktop = Atspi.get_desktop(0)
    if desktop is None or desktop.get_child_count() < 0:
        raise ValueError("AT-SPI unavailable")
    if req["action"] == "probe":
        if not wayland:
            from Xlib import display
            d = display.Display()
            try:
                return dict(ready=True, foreground=d.has_extension("XTEST"))
            finally:
                d.close()
        return dict(ready=True, foreground=False)
    if req["action"] == "windows":
        return dict(windows=[info for _, info in windows(desktop, req)][:256])
    if req["action"] == "restore":
        raise ValueError("Linux window restore requires a window-manager integration")
    if wayland and req["action"] != "observe":
        raise ValueError("Wayland observation only")
    window, info = next((node, info) for node, info in windows(desktop, req)
                        if info["window_id"] == req["window_id"] and info["pid"] == req["pid"])
    nodes = list(walk(window, [240]))
    if req["action"] == "observe":
        return dict(**info, elements=[data for _, data in nodes])
    node, = [n for n, data in nodes if data["element_token"] == req["element_token"]]
    if node.get_process_id() != req["pid"] or not own_process(req["pid"], req["host"]):
        raise ValueError("target changed")
    if req["delivery_mode"] == "foreground":
        return foreground(node, window, req)
    return background(node, req)


if __name__ == "__main__":
    try:
        print(json.dumps(run(json.load(sys.stdin)), ensure_ascii=False))
    except Exception as error:
        # Never echo UI data or input text in diagnostic messages.
        print(json.dumps({"error": type(error).__name__}))
        sys.exit(1)
