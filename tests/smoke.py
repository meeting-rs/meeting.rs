#!/usr/bin/env python3
"""Signaling tests against a running server: python3 tests/smoke.py [port | url].

Standard library only. The server allows 30 connections a minute per address.
"""
import base64, json, os, secrets, socket, ssl, sys, time
from urllib.parse import urlsplit

TARGET = sys.argv[1] if len(sys.argv) > 1 else "8787"
URL = urlsplit(TARGET if "://" in TARGET else f"http://localhost:{TARGET}")
TLS = URL.scheme == "https"
ORIGIN = f"{URL.scheme}://{URL.netloc}"

def new_id():
    return secrets.token_hex(16)

def handshake(path, origin=ORIGIN):
    s = socket.create_connection((URL.hostname, URL.port or (443 if TLS else 80)), timeout=10)
    if TLS:
        s = ssl.create_default_context().wrap_socket(s, server_hostname=URL.hostname)
    key = base64.b64encode(os.urandom(16)).decode()
    s.sendall((f"GET {path} HTTP/1.1\r\nHost: {URL.netloc}\r\nUpgrade: websocket\r\n"
               f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n"
               f"Origin: {origin}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
    head = b""
    while not head.endswith(b"\r\n\r\n"):
        chunk = s.recv(1)
        if not chunk:
            break
        head += chunk
    return s, int(head.split()[1])

class Client:
    def __init__(self, room, peer=None):
        self.s, status = handshake(f"/websocket/{room}?peer={peer or new_id()}")
        assert status == 101, status

    def _read(self, n):
        data = b""
        while len(data) < n:
            chunk = self.s.recv(n - len(data))
            if not chunk:
                raise ConnectionError("closed")
            data += chunk
        return data

    def _write(self, data, opcode):
        mask = os.urandom(4)
        if len(data) < 126:
            size = bytes([0x80 | len(data)])
        else:
            size = bytes([0x80 | 127]) + len(data).to_bytes(8, "big")
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(data))
        self.s.sendall(bytes([0x80 | opcode]) + size + mask + masked)

    def send(self, value):
        self._write(json.dumps(value).encode(), 1)

    def send_raw(self, text):
        self._write(text.encode(), 1)

    def recv(self):
        first, size = self._read(2)
        size &= 0x7F
        if size >= 126:
            size = int.from_bytes(self._read(2 if size == 126 else 8), "big")
        data = self._read(size)
        if first & 0x0F == 8:
            raise ConnectionError("closed")
        return json.loads(data)

    def close(self):
        try:
            self._write(b"", 8)
        finally:
            self.s.close()

def paired(room):
    a = Client(room)
    b = Client(room)
    for client, role in ((a, "Initiator"), (b, "Responder")):
        ready = client.recv()["Ready"]
        assert ready["role"] == role, ready
        assert ready["ice_servers"][0]["urls"], ready
    return a, b

def pairs_and_relays():
    room = new_id()
    a, b = paired(room)
    a.send({"Offer": "o"}); assert b.recv() == {"Signal": {"Offer": "o"}}
    b.send({"Answer": "a"}); assert a.recv() == {"Signal": {"Answer": "a"}}
    third = Client(room)
    assert "two people" in third.recv()["Error"]
    a.close(); b.close(); third.close()

def another_can_join_after_one_leaves():
    room = new_id()
    a, b = paired(room)
    a.close()
    assert b.recv() == "PeerLeft"
    c = Client(room)
    assert b.recv()["Ready"]["role"] == "Initiator"
    assert c.recv()["Ready"]["role"] == "Responder"
    b.close(); c.close()

def a_reconnect_replaces_the_old_socket():
    room, peer = new_id(), new_id()
    old = Client(room, peer)
    new = Client(room, peer)
    assert "another tab" in old.recv()["Error"]
    other = Client(room)
    assert new.recv()["Ready"]["role"] == "Initiator"
    assert other.recv()["Ready"]["role"] == "Responder"
    old.close(); new.close(); other.close()

def bad_input_only_removes_the_sender():
    for bad in ("not json", '"PeerLeft"', json.dumps({"Offer": "x" * 70_000})):
        a, b = paired(new_id())
        a.send_raw(bad)
        assert "Error" in a.recv()
        assert b.recv() == "PeerLeft"
        a.close(); b.close()

def bad_requests_are_refused():
    room, peer = new_id(), new_id()
    assert handshake(f"/websocket/{room}?peer={peer}", origin="https://evil.example")[1] == 403
    assert handshake(f"/websocket/short?peer={peer}")[1] == 400
    assert handshake(f"/websocket/{room}")[1] == 400

failed = 0
for test in (pairs_and_relays, another_can_join_after_one_leaves,
             a_reconnect_replaces_the_old_socket, bad_input_only_removes_the_sender,
             bad_requests_are_refused):
    try:
        test()
        print("PASS", test.__name__)
    except Exception as e:
        failed += 1
        print("FAIL", test.__name__, type(e).__name__, e)
    time.sleep(0.2)
sys.exit(1 if failed else 0)
