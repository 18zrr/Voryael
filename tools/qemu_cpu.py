"""Host execution time of the distinct QEMU vCPU threads in a fixed VM."""
import os
from pathlib import Path


class CpuTime:
    """Sample the same threads throughout a test, excluding the I/O main loop."""

    def __init__(self, vm):
        tids = sorted({cpu["thread-id"] for cpu in vm.cmd("query-cpus-fast")})
        if not tids:
            raise RuntimeError("no QEMU vCPU threads")
        # /proc/<tid>/stat can report process totals. Only task/<tid> is
        # per-thread. Single-thread TCG may share one thread across CPUs.
        status = Path(f"/proc/{tids[0]}/status").read_text().splitlines()
        pid = next(s.split()[1] for s in status if s.startswith("Tgid:"))
        self.tasks = [Path(f"/proc/{pid}/task/{tid}") for tid in tids]
        self.hz = os.sysconf("SC_CLK_TCK")

    def sample(self):
        """Return user + system CPU seconds for each distinct vCPU thread."""
        times = []
        for task in self.tasks:
            fields = (task / "stat").read_text().rsplit(")", 1)[1].split()
            times.append((int(fields[11]) + int(fields[12])) / self.hz)
        return times

    def __call__(self):
        return sum(self.sample())
