"""Calls into the end of the program, which the file of the Smartmi does not have. Only code
that has asked for the board may make them.
Usage: families.py ELF"""
import glob, os, re, struct, subprocess, sys

elf = sys.argv[1]
data = open(elf, "rb").read()
objdump = glob.glob(os.path.expanduser("~/.rustup/toolchains/*/lib/rustlib/*/bin/llvm-objdump"))[0]
(shoff,), (count, names) = struct.unpack_from("<I", data, 32), struct.unpack_from("<HH", data, 48)
headers = [struct.unpack_from("<10I", data, shoff + 40 * i) for i in range(count)]
text = lambda at: data[at:data.index(b"\0", at)].decode()
sections = [text(headers[names][4] + h[0]) for h in headers]
# A symbol's name tells its section. Addresses do not: some parts share them.
home = {}
for h in headers:
    if h[1] == 2:
        for at in range(h[4], h[4] + h[5], 16):
            name, _, _, _, _, index = struct.unpack_from("<IIIBBH", data, at)
            if 0 < index < count:
                home[text(headers[h[6]][4] + name)] = sections[index]
span = {name: (h[3], h[5]) for name, h in zip(sections, headers)}
ONLY = {".only_st": {"mb3", "mb5a", "meb1", "mb5", "vb4"}, ".only_elite": {"mb3", "mb5a", "meb1", "mb5", "vb4"}}
ALL = {"mb3", "mb5a", "meb1", "mb5", "vb4", "za1"}
# These ask first which board it is.
ASKS = re.compile(r"purifier_ports|embassy_main_task|OUTLINED|app_purifier(5model|8identity|6health)"
                  r"|ports_st5board4f4124init|ports_gd5board4gd324init")
wrong, frames, section, function = set(), [], "", ""
out = subprocess.run([objdump, "-d", "--no-show-raw-insn", elf], capture_output=True, text=True, check=True).stdout
# Where two sections share addresses, objdump names a target after either: go by name and address.
at_address = {}
for h in headers:
    if h[1] == 2:
        for at in range(h[4], h[4] + h[5], 16):
            name, value, _, _, _, index = struct.unpack_from("<IIIBBH", data, at)
            if 0 < index < count:
                at_address.setdefault(value & ~1, set()).add(sections[index])
for line in out.splitlines():
    if m := re.match(r"Disassembly of section (\S+):", line):
        section = m[1]
    elif m := re.match(r"^[0-9a-f]+ <(.*)>:", line):
        function = m[1]
    elif m := re.search(r"\s0x([0-9a-f]+) <([^>+]+)", line):
        to = int(m[1], 16)
        low, size = span[section]
        if low <= to < low + size and (section in at_address.get(to, ()) or not re.search(r"\sbl\s", line)):
            continue  # Here, also when another part has something else at this address.
        targets = at_address.get(to, {home.get(m[2], "")})
        if targets <= {""}:
            continue
        have = ONLY.get(section, ALL)
        fits = any(have <= ONLY.get(t, ALL) for t in targets)
        if not fits and not ASKS.search(function):
            wrong.add((section, function[:90], tuple(sorted(targets)), m[2][:90]))
    if m := re.search(r"\bsub(?:w|\.w)?\s+sp, (?:sp, )?#0x([0-9a-f]+)", line):
        frames.append((int(m[1], 16), function[:80]))
print(*sorted(map(str, wrong)), sep="\n")
print("calls into a part that is not there:", len(wrong))
sys.exit(bool(wrong))
