"""A MIIO host on the selected UART, standing in for the ESP32 (docs/MIIO_EXTENSIONS.md).

It answers the MCU the way our ESP32 does: `ok` to the identity lines, reports, results and
events, its network token to `net`, `0` to `time posix`, and a queued `down` line (or
`down none`) to each `get_down`. Everything the MCU says is kept for the tests: the lines, the
property values from `properties_changed` and `result`, the result codes and the events.

Time is the virtual time this library has run the machine for, in milliseconds, since
`Host Start`.
"""

from collections import deque

from robot.libraries.BuiltIn import BuiltIn


class MiioHost:
    ROBOT_LIBRARY_SCOPE = "TEST"

    def __init__(self):
        self.path = None
        self._clear()

    def _clear(self):
        self.offset = 0
        self.carry = ""
        self.now = 0
        self.lines = []
        self.queue = deque()
        self.props = {}
        self.results = []
        self.events = []
        self.history = []
        self.silent = False
        self.network = "offline"
        self.poll_answer = "none"
        self.event_answers = {}
        self.polls = 0
        self.asked = None

    # Machine access -------------------------------------------------------------------------

    def _exec(self, command):
        return BuiltIn().run_keyword("Execute Command", command)

    def _write(self, text):
        for byte in (text + "\r").encode("latin-1"):
            self._exec(f"sysbus.{self.uart} WriteChar 0x{byte:02x}")

    def send_particle_sample(self, product, flag=0, index=8):
        """One synthetic H44 frame, 20 PM2.5 and 80 in the third word."""
        uart = "usart2" if product in ("meb1", "vb4") else "uart4"
        data = bytearray([0x44, 0x4D, 0, 28]) + bytearray(26)
        data[7], data[9], data[11], data[29] = 20, 80, int(index), int(flag)
        data.extend(sum(data).to_bytes(2, "big"))
        for byte in data:
            self._exec(f"sysbus.{uart} WriteChar 0x{byte:02x}")

    def _read(self):
        with open(self.path, "rb") as handle:
            handle.seek(self.offset)
            data = handle.read()
        self.offset += len(data)
        return data.decode("latin-1")

    # Keywords: lifetime -----------------------------------------------------------------------

    def key_events_between(self, before, after):
        """Presses recognised between two Key Counts readings, as {id, action}."""
        return key_events_between(before, after)

    def host_start(self, path, uart="usart1"):
        """Capture the selected UART into `path` and start with an empty host state."""
        self._clear()
        self.path = path
        self.uart = uart
        open(path, "wb").close()
        BuiltIn().run_keyword("Execute File Command", f"sysbus.{self.uart} CreateFileBackend", path, "true")

    def host_stop(self):
        if self.path:
            BuiltIn().run_keyword("Execute File Command", f"sysbus.{self.uart} CloseFileBackend", self.path)
            self.path = None

    def host_started(self):
        return self.path is not None

    def host_skip(self):
        """Drop what the MCU wrote while nobody answered (the ESP32 was not there yet)."""
        if self.path:
            self._read()
            self.carry = ""

    def host_silent(self, silent=True):
        """Stop (or resume) answering: the ESP32 is gone."""
        self.silent = BuiltIn().convert_to_boolean(silent)

    def host_answer_polls_with(self, answer):
        """`none` (default) or `update` (`down update_fw` to every poll)."""
        self.poll_answer = answer

    def host_answer_event(self, siid, eiid, answer):
        """Answer `event_occured siid eiid` with `ok`, `error` or nothing (`none`)."""
        self.event_answers[(int(siid), int(eiid))] = answer

    def host_write_raw(self, text):
        """Write `text` and a CR, outside the exchange."""
        self._write(text)

    # Keywords: running ------------------------------------------------------------------------

    def host_run(self, ms, step=20):
        """Run the machine for `ms`, answering the MCU every `step` ms."""
        ms = int(ms)
        step = int(step)
        done = 0
        while done < ms:
            chunk = min(step, ms - done)
            BuiltIn().run_keyword("Run Ms", chunk)
            done += chunk
            self.now += chunk
            self._pump()

    def _pump(self):
        if not self.path:
            return
        text = self.carry + self._read()
        parts = text.split("\r")
        self.carry = parts[-1]
        for raw in parts[:-1]:
            line = raw.lstrip("\n")
            if not line:
                continue
            self.lines.append((self.now, line))
            reply = self._answer(line)
            if reply is not None and not self.silent:
                self._write(reply)

    def _answer(self, line):
        words = line.split(" ")
        verb = words[0]
        if line == "echo off" or verb in ("model", "ble_config", "mcu_version", "restore"):
            return "ok"
        if verb == "properties_changed":
            self._take_values(words[1:], with_code=False)
            return "ok"
        if verb == "result":
            self.results.append((self.now, line))
            self._take_values(words[1:], with_code=True)
            self.asked = None
            return "ok"
        if verb == "event_occured" and len(words) == 3:
            key = (int(words[1]), int(words[2]))
            self.events.append((self.now, key[0], key[1]))
            answer = self.event_answers.get(key, "ok")
            return None if answer == "none" else answer
        if line == "net":
            return self.network
        if line == "time posix":
            return "0"
        if line == "get_down":
            self.polls += 1
            if self.queue:
                down = self.queue.popleft()
                kind = down.split(" ")[1] if " " in down else ""
                self.asked = {"get_properties": "get", "set_properties": "set"}.get(kind)
                return down
            if self.poll_answer == "update":
                return "down update_fw"
            return "down none"
        return None

    def _take_values(self, words, with_code):
        """`s p value ...` (report) or `s p code [value] ...` (result; a value only for a read
        that succeeded). A quoted value keeps its spaces."""
        tokens = _tokens(words)
        index = 0
        reading = self.asked == "get"
        while index + 1 < len(tokens):
            siid, piid = tokens[index], tokens[index + 1]
            index += 2
            if not (siid.isdigit() and piid.isdigit()):
                return
            key = (int(siid), int(piid))
            if with_code:
                if index >= len(tokens):
                    return
                code = int(tokens[index])
                index += 1
                if code != 0 or not reading:
                    continue
            if index >= len(tokens):
                return
            self.props[key] = tokens[index]
            self.history.append((self.now, key, tokens[index]))
            index += 1

    # Keywords: asking ------------------------------------------------------------------------

    def host_queue(self, line):
        """Answer a later poll with `line`."""
        self.queue.append(line)

    def host_ask(self, line, limit=2000):
        """Answer the next poll with `line` and return the `result` line that follows."""
        start = len(self.results)
        self.queue.append(line)
        waited = 0
        while waited < int(limit):
            self.host_run(20)
            waited += 20
            if len(self.results) > start:
                return self.results[start][1]
        raise AssertionError(f"miio host: no result for {line!r} within {limit} ms")

    def host_set(self, siid, piid, value, limit=2000):
        """`set_properties siid piid value`; returns the result code."""
        line = self.host_ask(f"down set_properties {siid} {piid} {value}", limit)
        words = line.split(" ")
        return int(words[3])

    def host_get(self, siid, piid, limit=2000):
        """`get_properties siid piid`; returns the value as text, or the code if it is not 0."""
        line = self.host_ask(f"down get_properties {siid} {piid}", limit)
        tokens = _tokens(line.split(" ")[1:])
        code = int(tokens[2])
        if code != 0:
            return code
        return tokens[3]

    def host_action(self, siid, aiid, limit=2000):
        line = self.host_ask(f"down action {siid} {aiid}", limit)
        return int(line.split(" ")[3])

    def host_wait_value(self, siid, piid, expected, limit=2000, every=200):
        """Read `siid piid` every `every` ms until it equals `expected`; fail after `limit`."""
        expected = str(expected)
        waited = 0
        last = None
        while waited <= int(limit):
            before = self.now
            last = self.host_get(siid, piid)
            if str(last) == expected:
                return last
            self.host_run(int(every))
            waited += self.now - before
        raise AssertionError(
            f"miio host: {siid}:{piid} is {last!r}, not {expected!r}, after {limit} ms"
        )

    def host_wait_event(self, siid, eiid, limit=2000, since=None):
        """Run until `event_occured siid eiid` arrives (after time `since`); return its time."""
        since = self.now if since is None else int(since)
        waited = 0
        while True:
            for when, s, e in self.events:
                if when >= since and (s, e) == (int(siid), int(eiid)):
                    return when
            if waited >= int(limit):
                raise AssertionError(
                    f"miio host: event {siid} {eiid} missing within {limit} ms"
                )
            self.host_run(20)
            waited += 20

    def host_wait_line(self, prefix, limit=2000, since=None):
        """Run until a line starting with `prefix` arrives (after time `since`); return it."""
        since = self.now if since is None else int(since)
        waited = 0
        while True:
            for when, line in self.lines:
                if when >= since and line.startswith(prefix):
                    return line
            if waited >= int(limit):
                raise AssertionError(f"miio host: no {prefix!r} line within {limit} ms")
            self.host_run(20)
            waited += 20

    def host_establish(self, limit=4000):
        """Answer the identity lines and the first poll, then probe 91:1 (arms service 91)."""
        self.host_wait_line("get_down", limit, since=0)
        version = self.host_get(91, 1)
        if str(version) != "1":
            raise AssertionError(f"miio host: probe answered {version!r}")

    # Keywords: looking -----------------------------------------------------------------------

    def host_value(self, siid, piid):
        """The last value the MCU gave for `siid piid` (report or read), or None."""
        return self.props.get((int(siid), int(piid)))

    def host_events(self, siid=None, eiid=None, since=0):
        return [
            (when, s, e)
            for when, s, e in self.events
            if when >= int(since)
            and (siid is None or s == int(siid))
            and (eiid is None or e == int(eiid))
        ]

    def host_history(self, siid, piid, since=0):
        """Every value the MCU gave for `siid piid` (reports and reads) after `since`, in order."""
        key = (int(siid), int(piid))
        return [value for when, k, value in self.history if k == key and when >= int(since)]

    def host_lines(self, prefix="", since=0):
        return [line for when, line in self.lines if when >= int(since) and line.startswith(prefix)]

    def host_now(self):
        return self.now

    def host_text(self, since=0):
        """Every line since `since`, joined by CR, as the old raw capture."""
        return "\r".join(self.host_lines("", since))


def _tokens(words):
    """Join the words of a quoted value back together."""
    out = []
    current = None
    for word in words:
        if current is not None:
            current += " " + word
            if word.endswith('"'):
                out.append(current)
                current = None
            continue
        if word.startswith('"') and (len(word) == 1 or not word.endswith('"')):
            current = word
            continue
        out.append(word)
    if current is not None:
        out.append(current)
    return out


def key_events_between(before, after):
    """Presses recognised between two Key Counts readings, as {id, action}."""
    events = []
    for index in range(4):
        for _ in range(int(after[index]) - int(before[index])):
            events.append({"id": index // 2, "action": "LongPress" if index % 2 else "Press"})
    return events
