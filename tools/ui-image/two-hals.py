"""Embassy's HAL and its PAC once per family, as crates of different names: Cargo builds one
crate for one chip only. Copied from Cargo's registry into vendor/, only names change."""
import glob, os, re, shutil, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "../../vendor")
SKIP = shutil.ignore_patterns(".cargo-ok", ".cargo_vcs_info.json", "Cargo.lock", "Cargo.toml.orig")


def copy(crate, to, edits):
    found = glob.glob(os.path.expanduser(f"~/.cargo/registry/src/*/{crate}"))
    if not found:
        sys.exit(f"{crate} is not in Cargo's registry: run cargo fetch in mcu first")
    to = os.path.join(OUT, to)
    shutil.rmtree(to, ignore_errors=True)
    shutil.copytree(found[0], to, ignore=SKIP)
    path = os.path.join(to, "Cargo.toml")
    text = open(path, encoding="utf-8").read()
    for pattern, new, count in edits:
        text, n = re.subn(pattern, new, text)
        assert n == count, (crate, pattern, n)
    open(path, "w", encoding="utf-8").write(text)


for family in ("f1", "f4"):
    pac = [(r'(\[(?:build-)?dependencies\.stm32-metapac\]\n)version = "21"',
            rf'\1package = "stm32-metapac-{family}"\npath = "../pac-{family}"', 2)]
    # It exports a symbol under a fixed name, so one of the two gets another.
    internal = [(r'(\[dependencies\.embassy-hal-internal\]\n)version = "0\.5\.0"',
                 r'\1package = "embassy-hal-internal-f4"\npath = "../hi-f4"', 1)] if family == "f4" else []
    copy("embassy-stm32-0.6.0", f"es-{family}", [
        (r'(?m)^name = "embassy-stm32"$', f'name = "embassy-stm32-{family}"', 1),
        (r'(?m)^name = "embassy_stm32"$', f'name = "embassy_stm32_{family}"', 1), *pac, *internal])
    copy("stm32-metapac-21.0.0", f"pac-{family}", [
        (r'(?m)^name = "stm32-metapac"$', f'name = "stm32-metapac-{family}"', 1)])
copy("embassy-hal-internal-0.5.0", "hi-f4", [
    (r'(?m)^name = "embassy-hal-internal"$', 'name = "embassy-hal-internal-f4"', 1)])
path = os.path.join(OUT, "hi-f4/src/macros.rs")
text = open(path, encoding="utf-8").read()
assert text.count("_EMBASSY_DEVICE_PERIPHERALS") == 3
open(path, "w", encoding="utf-8").write(text.replace("_EMBASSY_DEVICE_PERIPHERALS", "_EMBASSY_DEVICE_PERIPHERALS_F4"))
