"""Local acceptance fixture. Preserve the original single A record and NXDOMAINs."""

import socketserver
import struct
import time


def observe(label):
    print(f"dns:{time.time_ns() // 1_000_000}:{label}", flush=True)


def respond(data):
    if len(data) < 17 or len(data) > 512 or data[4:6] != b"\x00\x01":
        return None, "oversize" if len(data) > 512 else "invalid"
    end = data.find(b"\x00", 12)
    if end < 12 or len(data) < end + 5:
        return None, "invalid"
    query = data[12:end + 5]
    name = data[12:end + 1].lower()
    known = name == b"\x12aliasagent-fixture\x06cpolar\x02cn\x00"
    found = known and query[-4:] == b"\x00\x01\x00\x01"
    answer = b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 5, 4) + b"\xc0\x00\x02\x40" if found else b""
    packet = data[:2] + struct.pack("!HHHHH", 0x8480 if known else 0x8483, 1, int(found), 0, 0) + query + answer
    if known:
        label = "fixture-a" if found else {
            b"\x00\x1c\x00\x01": "fixture-aaaa",
            b"\x00\x41\x00\x01": "fixture-https",
        }.get(query[-4:], "fixture-other")
    elif name == b"\x19aliasagent-fixture-second\x06cpolar\x02cn\x00":
        label = "secondary"
    elif name.endswith(b"\x06cpolar\x02cn\x00"):
        label = "other-cpolar"
    else:
        label = "other"
    return packet, label


class Fixture(socketserver.BaseRequestHandler):
    def handle(self):
        data, sock = self.request
        packet, label = respond(data)
        if packet:
            try:
                sock.sendto(packet, self.client_address)
            except OSError:
                observe("send-error")
                return
        observe(label)


if __name__ == "__main__":
    with socketserver.UDPServer(("127.0.0.2", 53), Fixture) as server:
        observe("listening")
        server.serve_forever()
