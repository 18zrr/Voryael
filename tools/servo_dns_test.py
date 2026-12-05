"""Verify the guest resolver on an isolated Ethernet link to QEMU's test NIC."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import socket
import struct
import zlib

from test_native_run import run


def verify_guest_dns(work, binary, kernel, notices):
    """Offer the guest DHCP and DNS, and return concurrent replies out of order."""
    from scapy.layers.dhcp import BOOTP, DHCP
    from scapy.layers.dns import DNS, DNSRR
    from scapy.layers.inet import IP, UDP
    from scapy.layers.l2 import ARP, Ether

    gateway, guest = "192.0.2.1", "192.0.2.42"
    mac = "02:00:00:00:00:01"
    records = {"first.test": "198.51.100.10", "second.test": "203.0.113.20"}

    def serve(listener):
        seen = set()
        pending = {}
        with closing(listener.accept()[0]) as link, link.makefile("rb") as frames:
            link.settimeout(35)

            def send(packet):
                data = bytes(packet)
                link.sendall(struct.pack("!I", len(data)) + data)

            while header := frames.read(4):
                size, = struct.unpack("!I", header)
                if size > 65536:
                    raise ValueError(f"Oversized QEMU Ethernet frame: {size}")
                frame = Ether(frames.read(size))
                reply = Ether(src=mac, dst=frame.src)
                if DHCP in frame:
                    kind = next((v[1] for v in frame[DHCP].options if v[0] == "message-type"), None)
                    if kind in (1, 3):
                        send(reply / IP(src=gateway, dst="255.255.255.255") / UDP(sport=67, dport=68)
                             / BOOTP(op=2, xid=frame[BOOTP].xid, chaddr=frame[BOOTP].chaddr,
                                     yiaddr=guest, siaddr=gateway)
                             / DHCP(options=[("message-type", "offer" if kind == 1 else "ack"),
                                             ("server_id", gateway), ("lease_time", 600),
                                             ("subnet_mask", "255.255.255.0"), ("router", gateway),
                                             ("name_server", gateway), "end"]))
                elif ARP in frame and frame[ARP].op == 1 and frame[ARP].pdst == gateway:
                    send(reply / ARP(op=2, hwsrc=mac, psrc=gateway, hwdst=frame.src, pdst=frame[ARP].psrc))
                elif DNS in frame and frame[IP].dst == gateway and frame[UDP].dport == 53:
                    query = frame[DNS]
                    name = query.qd[0].qname.decode("ascii").rstrip(".")
                    assert query.qd[0].qtype == 1
                    seen.add(name)
                    envelope = reply / IP(src=gateway, dst=guest) / UDP(sport=53, dport=frame[UDP].sport)
                    if name in records:
                        pending[name] = envelope / DNS(id=query.id, qr=1, aa=1, rd=query.rd, qd=query.qd,
                                                       an=DNSRR(rrname=query.qd[0].qname, rdata=records[name]))
                        if pending.keys() == records.keys():
                            for response in reversed(pending.values()):
                                send(response)
                            pending.clear()
                    elif name == "missing.test":
                        send(envelope / DNS(id=query.id, qr=1, aa=1, rd=query.rd, rcode=3, qd=query.qd))
                    else:
                        assert name == "cancel.test"
        return seen

    doc = work / "dns-command"
    doc.write_bytes(zlib.compress(b"dns-batch\0first.test second.test missing.test cancel.test"))
    with socket.create_server(("127.0.0.1", 0)) as listener:
        listener.settimeout(30)
        port = listener.getsockname()[1]
        for grant in (False, True):
            with ThreadPoolExecutor(max_workers=1) as pool:
                peer = pool.submit(serve, listener)
                expected = ["198.51.100.10:80 203.0.113.20:80; NXDOMAIN; cancelled", "[runelf] status=0"]
                run(work, [("app", binary), ("doc", doc)],
                    expected if grant else ["Network access not granted.", "[runelf] status=1"],
                    entry="zenapp", mode="zenapp-document" + (" zenapp-network" if grant else ""),
                    kernel=kernel, nic=f"socket,model=e1000,connect=127.0.0.1:{port}",
                    extra_files=[("notices.zip", notices)])
                assert peer.result() == (records.keys() | {"missing.test", "cancel.test"} if grant else set())
