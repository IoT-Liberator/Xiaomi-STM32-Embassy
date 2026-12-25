import sys
from pathlib import Path
import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from leakcheck import check

@pytest.mark.stock
def test_private_material_is_absent(stock_path):
    assert not check(stock_path), 'Private-image match: see leakcheck for offsets'
