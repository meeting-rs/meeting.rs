#!/usr/bin/env python3
"""Signaling smoke test: python3 smoke.py [port]. Standard library only."""
import base64, json, os, socket, sys, time

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 3000

class Client:
    def __init__(self):
        self.s = socket.create_connection(("127.0.0.1", PORT), timeout=3)
        key = base64.b64encode(os.urandom(16)).decode()
        self.s.sendall((f"GET /websocket HTTP/1.1\r\nHost: localhost:{PORT}\r\nUpgrade: websocket\r\n"
                        f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n"
                        "Sec-WebSocket-Version: 13\r\n\r\n").encode())
        head = b""
        while not head.endswith(b"\r\n\r\n"):
            head += self._read(1)
        assert b" 101 " in head, head

    def _read(self, n):
        data = b""
        while len(data) < n:
            chunk = self.s.recv(n - len(data))
            if not chunk:
                raise ConnectionError("closed")
            data += chunk
        return data

    def send(self, value, raw=False, opcode=1):
        data = (value if raw else json.dumps(value)).encode()
        mask = os.urandom(4)
        assert len(data) < 126
        self.s.sendall(bytes([0x80 | opcode, 0x80 | len(data)]) + mask
                       + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def recv(self):
        first, size = self._read(2)
        size &= 0x7F
        if size == 126:
            size = int.from_bytes(self._read(2), "big")
        data = self._read(size)
        if first & 0x0F == 8:
            raise ConnectionError("closed")
        return json.loads(data)

    def close(self):
        try:
            self.send("", raw=True, opcode=8)
        finally:
            self.s.close()

def join(name):
    c = Client()
    c.send({"Passphrase": name})
    return c

def pairing():
    room = f"r{time.time()}"
    a = join(room); time.sleep(0.2); b = join(room)
    assert a.recv() == {"Role": "Initiator"}
    assert b.recv() == {"Role": "Responder"}
    a.send({"Offer": "o"}); assert b.recv() == {"Offer": "o"}
    b.send({"Answer": "a"}); assert a.recv() == {"Answer": "a"}
    assert "Error" in join(room).recv()
    a.close(); b.close()

def abandoned_passphrase_is_freed():
    room = f"x{time.time()}"
    join(room).close(); time.sleep(0.5)
    a = join(room); time.sleep(0.2); b = join(room)
    assert a.recv() == {"Role": "Initiator"}
    assert b.recv() == {"Role": "Responder"}
    a.close(); b.close()

def bad_input_does_not_take_server_down():
    c = join(f"y{time.time()}"); time.sleep(0.2)
    c.send("not json", raw=True); time.sleep(0.5)
    Client().close()

failed = 0
for test in (pairing, abandoned_passphrase_is_freed, bad_input_does_not_take_server_down):
    try:
        test()
        print("PASS", test.__name__)
    except Exception as e:
        failed += 1
        print("FAIL", test.__name__, type(e).__name__, e)
sys.exit(1 if failed else 0)
