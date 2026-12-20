"""Exercise the guest transport and TLS verifier against loopback-only test servers."""
import contextlib
from datetime import datetime, timedelta, timezone
import http.server
import ssl
import subprocess
import threading
import tarfile
import zlib
import socketserver

from test_native_run import run


def verify_webview_http(work, binary, kernel, notices):
    """Render a redirected page fetched by Servo itself over the guest NIC."""
    requests = []

    class Page(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.path == "/redirect":
                self.send_response(302)
                self.send_header("Location", "/article")
                self.end_headers()
            elif self.path == "/article":
                body = (b"<!doctype html><body style='background:red'><script>"
                        b"document.body.style.backgroundColor='rgb('+[21,39,73].map(v=>2*v).join(',')+')'"
                        b"</script>")
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            else:
                self.send_error(404)

        def log_message(self, *_):
            pass

    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        address = work / "address"
        address.write_text(f"http://10.0.2.2:{server.server_port}/redirect")
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            run(work, [("app", binary), ("url", address)], ["Servo WebView 160x120 center #2a4e92ff",
                "[runelf] status=0"], entry="zenapp", mode="zenapp-url zenapp-network",
                kernel=kernel, nic="user,model=e1000", extra_files=[("notices.zip", notices)])
            if requests[:2] != ["/redirect", "/article"]:
                raise RuntimeError(f"WebView redirect did not reach the guest's HTTP peer: {requests}")
        finally:
            server.shutdown()
            thread.join()


def verify_tcp_descriptors(work, binary, kernel, runtime_notices=None):
    """Keep both connections live; neither can complete if they share a stream."""
    both_requests = threading.Barrier(2)

    class Pair(socketserver.BaseRequestHandler):
        def handle(self):
            payload = self.request.recv(1)
            both_requests.wait(timeout=30)
            self.request.sendall(payload.lower())

    with socketserver.ThreadingTCPServer(("127.0.0.1", 0), Pair) as server:
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            doc = work / "tcp-port"
            port = server.server_address[1].to_bytes(2, "big")
            doc.write_bytes(zlib.compress(b"tcp\0" + port) if runtime_notices else port)
            denied = ["Network access not granted.", "[runelf] status=1"] if runtime_notices else ["[runelf] status=13"]
            for grant, expected in [(False, denied),
                                    (True, ["two independent TCP replies and EOF", "[runelf] status=0"])]:
                run(work, [("app", binary), ("doc", doc)], expected, entry="zenapp",
                    mode="zenapp-document" + (" zenapp-network" if grant else ""),
                    kernel=kernel, nic="user,model=e1000",
                    extra_files=[("notices.zip", runtime_notices)] if runtime_notices else [])
            if runtime_notices:
                doc.write_bytes(zlib.compress(b"mio\0" + port))
                run(work, [("app", binary), ("doc", doc)], ["two Mio sockets, re-registration and cross-thread wake",
                    "[runelf] status=0"], entry="zenapp", mode="zenapp-document zenapp-network",
                    kernel=kernel, nic="user,model=e1000", extra_files=[("notices.zip", runtime_notices)])
        finally:
            server.shutdown()
            thread.join()


def verify_guest_fetch(work, binary, kernel, notices, webview=False, runner=run):
    """Boot the same executable with independent trust, address and capability inputs."""
    host = "10.0.2.2"  # QEMU user network's host-loopback alias
    body = (b"<title>Page from the guest network test</title>"
            b"<style>html{background:#386b4d}</style>")
    requests = []

    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=work, check=True, stdout=subprocess.DEVNULL,
                       stderr=subprocess.PIPE)

    key_args = ("-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-sha256")
    openssl("req", "-new", "-x509", *key_args, "-days", "3", "-subj", "/CN=Guest test CA",
            "-addext", "basicConstraints=critical,CA:TRUE", "-keyout", "ca.key", "-out", "ca.pem")
    openssl("x509", "-in", "ca.pem", "-outform", "DER", "-out", "ca.der")
    ca = (work / "ca.der").read_bytes()

    class Page(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        redirect = None

        def do_GET(self):
            requests.append((self.server.server_port, self.path))
            if self.path == "/redirect" and self.redirect:
                self.send_response(302)
                self.send_header("Location", self.redirect)
                self.send_header("Content-Length", "0")
                self.end_headers()
            elif self.path == "/document":
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.send_header("Transfer-Encoding", "chunked")
                self.end_headers()
                for part in (body[:8], body[8:]):
                    self.wfile.write(f"{len(part):x}\r\n".encode() + part + b"\r\n")
                self.wfile.write(b"0\r\n\r\n")
            else:
                self.send_error(404)

        def log_message(self, *_):
            pass

    def serve(stack, label, san=None):
        server = stack.enter_context(http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page))
        if san:
            openssl("req", "-new", *key_args, "-keyout", f"{label}.key", "-out", f"{label}.csr",
                    "-subj", f"/CN={label}")
            ext = work / f"{label}.ext"
            ext.write_text(f"subjectAltName={san}\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n")
            openssl("x509", "-req", "-in", f"{label}.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
                    "-CAcreateserial", "-days", "2", "-extfile", ext, "-out", f"{label}.pem")
            tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            tls.load_cert_chain(work / f"{label}.pem", work / f"{label}.key")
            server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        stack.callback(thread.join)
        stack.callback(server.shutdown)
        return f"{'https' if san else 'http'}://{host}:{server.server_port}"

    def boot(url, root, expected, status, granted=True, rtc="base=utc"):
        doc = work / "doc"
        doc.write_bytes(zlib.compress(b"fetch\0" + url.encode() + b"\0" + root))
        runner(work, [("app", binary), ("doc", doc)], [expected, f"[runelf] status={status}"],
            entry="zenapp", mode="zenapp-document" + (" zenapp-network" if granted else ""),
            kernel=kernel, nic="user,model=e1000", rtc=rtc, extra_files=[("notices.zip", notices)])

    with contextlib.ExitStack() as stack:
        secure = serve(stack, "valid", f"IP:{host}") + "/document"
        wrong_name = serve(stack, "mismatch", "DNS:other.invalid") + "/document"
        plain = serve(stack, "http")
        Page.redirect = secure
        if webview:
            bundle = work / "qa-roots.tar"
            with tarfile.open(bundle, "w", format=tarfile.USTAR_FORMAT) as assets:
                assets.add(work / "ca.pem", arcname="qa-ca.pem")
            future = datetime.now(timezone.utc) + timedelta(days=7)
            for url, trust, rtc, valid in [
                (plain + "/redirect", True, "base=utc", True),
                (secure, False, "base=utc", False),
                (wrong_name, True, "base=utc", False),
                (secure, True, f"base={future:%Y-%m-%dT%H:%M:%S}", False),
            ]:
                requests.clear()
                address = work / "address"
                address.write_text(url)
                expected = (["Servo title: Page from the guest network test", "center #386b4dff"]
                            if valid else ["Servo title: Certificate error"])
                runner(work, [("app", binary), ("url", address), ("trust.tar", bundle)],
                    [*expected, "[runelf] status=0"], entry="zenapp", kernel=kernel, rtc=rtc,
                    mode="zenapp-network zenapp-url" + (" zenapp-document zenapp-resources" if trust else ""),
                    nic="user,model=e1000", extra_files=[("notices.zip", notices)])
                if valid and [p for _, p in requests][:2] != ["/redirect", "/document"]:
                    raise RuntimeError(f"Expected HTTP to HTTPS redirect: {requests}")
                if not valid and requests:
                    raise RuntimeError(f"Invalid certificate accepted: {requests}")
            return
        boot(plain + "/document", ca, "Network access not granted.", 1, granted=False)
        boot(plain + "/redirect", ca, "guest received: " + body.decode(), 0)
        boot(secure, b"", "UnknownIssuer", 1)
        boot(wrong_name, ca, "certificate not valid for name", 1)
        future = datetime.now(timezone.utc) + timedelta(days=7)
        boot(secure, ca, "certificate expired", 1, rtc=f"base={future:%Y-%m-%dT%H:%M:%S}")
