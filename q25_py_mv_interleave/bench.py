# -*- coding: utf-8 -*-
"""Print the two metrics for Track interleave profile over a chunked media record stream."""
import os
import sys
import time
import tracemalloc

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import cases
from core import InterleaveProfile


def run(data, step):
    inst = InterleaveProfile()
    for i in range(0, len(data), step):
        inst.feed(data[i:i + step])
    return inst.finish()


def main():
    data = cases.timing()
    t0 = time.perf_counter()
    run(data, 4096)
    dt = time.perf_counter() - t0
    tracemalloc.start()
    run(data, 4096)
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    print("bytes=%d seconds=%.4f MB/s=%.2f peak_bytes=%d"
          % (len(data), dt, len(data) / 1e6 / dt if dt else 0.0, peak))


main()
