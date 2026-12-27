"""Host execution time of the distinct QEMU vCPU threads in a fixed VM."""
import os
from pathlib import Path


class CpuTime:
    """Sample the same threads throughout a test, excluding the I/O main loop."""

    def __init__(self, vm):
        cpus = sorted(vm.cmd("query-cpus-fast"), key=lambda c: c["cpu-index"])
        tids = list(dict.fromkeys(cpu["thread-id"] for cpu in cpus))
        if not tids:
            raise RuntimeError("no QEMU vCPU threads")
        # /proc/<tid>/stat can report process totals. Only task/<tid> is
        # per-thread. Single-thread TCG may share one thread across CPUs.
        status = Path(f"/proc/{tids[0]}/status").read_text().splitlines()
        pid = next(s.split()[1] for s in status if s.startswith("Tgid:"))
        self.tasks = [Path(f"/proc/{pid}/task/{tid}") for tid in tids]
        self.hz = os.sysconf("SC_CLK_TCK")
        # Choose once for the whole VM. The two counters have different
        # accounting and must never be subtracted from each other. Some
        # hosts expose schedstat with three zeroes when accounting is off.
        try:
            precise = self._runtime_ns()
        except (OSError, ValueError):
            precise = []
        self.source = "schedstat" if any(precise) else "stat"

    def _runtime_ns(self):
        result = []
        for task in self.tasks:
            fields = (task / "schedstat").read_text().split()
            if len(fields) < 3 or not fields[0].isdecimal():
                raise ValueError(f"invalid schedstat for {task}")
            result.append(int(fields[0]))
        return result

    def ticks(self):
        """Historical per-task user + system ticks converted to seconds."""
        times = []
        for task in self.tasks:
            fields = (task / "stat").read_text().rsplit(")", 1)[1].split()
            times.append((int(fields[11]) + int(fields[12])) / self.hz)
        return times

    def sample(self):
        """CPU seconds in vCPU index order, counting shared threads once."""
        if self.source == "schedstat":
            return [ns / 1e9 for ns in self._runtime_ns()]
        return self.ticks()

    def __call__(self):
        return sum(self.sample())
