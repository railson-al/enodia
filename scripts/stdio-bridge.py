#!/usr/bin/env python3
"""Loopback TCP listener that serves each connection with `docker exec … sshd -i`.

Only used when the Docker daemon cannot route published ports to the host.
Usage: stdio-bridge.py PORT CONTAINER
"""
import socket
import subprocess
import sys
import threading

SSHD = [
    "/usr/sbin/sshd", "-i", "-e", "-f", "/dev/null",
    "-o", "PasswordAuthentication=yes", "-o", "PermitRootLogin=no",
    "-o", "UsePAM=no", "-o", "MaxSessions=50",
    "-o", "Subsystem=sftp internal-sftp",
]


def serve(conn: socket.socket, container: str) -> None:
    proc = subprocess.Popen(
        ["docker", "exec", "-i", container, *SSHD],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        bufsize=0,
    )

    def upstream() -> None:
        try:
            while data := conn.recv(65536):
                view = memoryview(data)
                while view:
                    view = view[proc.stdin.write(view):]
        except OSError:
            pass
        finally:
            try:
                proc.stdin.close()
            except OSError:
                pass

    threading.Thread(target=upstream, daemon=True).start()
    try:
        while data := proc.stdout.read(65536):
            conn.sendall(data)
    except OSError:
        pass
    finally:
        try:
            conn.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        conn.close()
        proc.terminate()
        proc.wait()


def main() -> None:
    port, container = int(sys.argv[1]), sys.argv[2]
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", port))
    listener.listen(64)
    while True:
        conn, _ = listener.accept()
        conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        threading.Thread(target=serve, args=(conn, container), daemon=True).start()


if __name__ == "__main__":
    main()
