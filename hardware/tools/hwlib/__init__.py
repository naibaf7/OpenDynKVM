"""Board registry + shared library helpers for the generated-hardware generators.

Every board-specific constant, netlist and spec lives in hardware/<name>/board.py; the
generators in hardware/tools/ only import it through load_board().
"""
import importlib
import os
import sys

HARDWARE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def load_board(name='kvm'):
    sys.path.insert(0, HARDWARE)
    try:
        mod = importlib.import_module(f'{name}.board')
    except ModuleNotFoundError as e:
        sys.exit(f"no board config for '{name}' (hardware/{name}/board.py missing: {e})")
    return mod
