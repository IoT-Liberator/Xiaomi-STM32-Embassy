"""Fixtures. The stock bootloader comes from the owner's private bundle and is never in git."""
import os
from pathlib import Path

import pytest

from stockboot.evidence import Absent, Misconfigured, locate


@pytest.fixture(scope='session')
def stock_path():
    result = locate(Path(__file__).resolve().parents[1])
    if isinstance(result, Misconfigured):
        pytest.fail('misconfigured: ' + result.msg, pytrace=False)
    if isinstance(result, Absent):
        pytest.skip('SKIP: private evidence bundle absent')
    return result.path


@pytest.fixture(scope='session')
def stock_flash(stock_path):
    return stock_path.read_bytes()


@pytest.fixture(scope='session')
def boot(stock_flash):
    """Sectors 0-1: the bootloader itself. Everything else in a scenario is synthetic."""
    return stock_flash[:0x8000]


@pytest.fixture(scope='session')
def packed_image():
    default = Path(__file__).resolve().parents[3] / 'mcu/target/pack/app-3h.slot.bin'
    path = Path(os.environ.get('AP3H_PACKED_IMAGE', str(default)))
    if not path.is_file():
        pytest.skip('SKIP: packed image absent (run cargo xtask pack)')
    return path.read_bytes()




def _standin(name):
    from stockboot import standin
    directory, configured = standin.directory()
    path = directory / name
    if not path.is_file():
        if configured:
            pytest.fail('misconfigured: AP3H_STANDIN_DIR has no ' + name, pytrace=False)
        pytest.skip('SKIP: stand-in images absent (cargo build --release in sim/standin)')
    return path.read_bytes()


@pytest.fixture(scope='session')
def standin_boot():
    """Sectors 0-1 as the stand-in bootloader of sim/standin fills them."""
    from stockboot import standin
    return standin.bootloader(_standin(standin.BOOT_NAME))


@pytest.fixture(scope='session')
def standin_app():
    """The stand-in stock application as a slot image."""
    from stockboot import standin
    return standin.slot(_standin(standin.APP_NAME))
