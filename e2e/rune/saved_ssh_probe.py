"""Exercise Native Settings with an isolated loopback SSH bastion."""
import getpass
import json
import shutil
import socket
import subprocess
import sys
import time
import unittest
from contextlib import contextmanager

from offline import key
from saved_ssh_editor import paste
from scenarios import tap, visible


@contextmanager
def loopback_bastion(root, *, forward_port=None):
    # Use a fresh host key and a separate fixture client identity.
    for name in ("bastion", "authorized-client", "rejected-client"):
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(root / name)],
                       check=True, timeout=5)
    authorized = root / "authorized_keys"
    options = "restrict"
    if forward_port is not None:
        options += f',port-forwarding,permitopen="127.0.0.1:{forward_port}"'
    authorized.write_text(options + " " + (root / "authorized-client.pub").read_text())
    with socket.socket() as port_reservation:
        port_reservation.bind(("127.0.0.1", 0))
        port = port_reservation.getsockname()[1]

    config = root / "sshd_config"
    config.write_text(
        f'Port {port}\nListenAddress 127.0.0.1\nHostKey "{root / "bastion"}"\n'
        f'PidFile "{root / "sshd.pid"}"\nAuthorizedKeysFile "{authorized}"\n'
        "StrictModes no\nAuthenticationMethods publickey\n"
        "PasswordAuthentication no\nKbdInteractiveAuthentication no\nUsePAM no\n"
        + ("DisableForwarding yes\n" if forward_port is None else
           f"AllowTcpForwarding local\nPermitOpen 127.0.0.1:{forward_port}\nLogLevel DEBUG1\n")
        + "PermitTTY no\nForceCommand /usr/bin/false\n"
    )
    log_path = root / "sshd.log"
    with log_path.open("w") as log, subprocess.Popen(
        ["/usr/sbin/sshd", "-D", "-e", "-f", str(config)], stdout=log, stderr=log,
    ) as daemon:
        try:
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                if daemon.poll() is not None:
                    break
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.2):
                        break
                except OSError:
                    time.sleep(.05)
            else:
                raise AssertionError("Loopback fixture did not start")
            if daemon.poll() is not None:
                raise AssertionError("Loopback fixture exited: " + log_path.read_text())
            yield port
        finally:
            if daemon.poll() is None:
                daemon.terminate()
                try:
                    daemon.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    daemon.kill()
                    daemon.wait(timeout=3)


class SavedSshProbeJourney:
    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("ssh-keygen"),
                         "Requires the macOS loopback OpenSSH fixture")
    def test_saved_ssh_probe_validates_authentication_and_returns_focus(self):
        settings = self.root / "settings.json"
        catalog = self.root / "tunnels.json"
        trust_store = self.root / "ssh_known_hosts.json"
        fixture = self.root / "probe-fixture"
        fixture.mkdir()
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")

        def snapshot(name):
            return self.artifacts / f"ssh-probe-{name}.png" if self.artifacts else None

        with loopback_bastion(fixture) as port:
            ssh = {"enabled": True, "host": "127.0.0.1", "port": port,
                   "username": getpass.getuser(), "authMethod": "private_key"}
            catalog.write_text(json.dumps([
                {"id": "allowed", "name": "Loopback SSH", "kind": "ssh",
                 "ssh": dict(ssh, privateKeyPath=str(fixture / "authorized-client"))},
                {"id": "rejected", "name": "Rejected SSH", "kind": "ssh",
                 "ssh": dict(ssh, privateKeyPath=str(fixture / "rejected-client"))},
            ]))
            initial_catalog = catalog.read_bytes()
            initial_connections = self.store.read_bytes()
            entry = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels")]
            open_probe = [*entry, tap(2.4, "tunnel-ssh-test-allowed")]
            valid_target = paste(3.4, "tunnel-test-port", "5432")
            prepared = self.replay(open_probe, until=3.1, size="960x640", snap=snapshot("light-960"))
            self.expect_rendered(prepared, key="tunnel-test-target-hint")
            self.expect_rendered(prepared, key="tunnel-test-scope")
            cancelled = self.replay([
                *open_probe, *paste(3.4, "tunnel-test-port", "0"),
                tap(4.2, "tunnel-test-run"), key(4.8, "Escape"),
            ], until=5.5, size="960x640")
            self.assertFalse(visible(cancelled, key="tunnel-test-dialog"))
            self.assertTrue(any(element.get("focused") and element.get("key") == "tunnel-ssh-test-allowed"
                                for element in cancelled["elements"]))
            self.assertFalse(trust_store.exists())

            settings.write_text('{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8")
            success = self.replay([
                *open_probe, *valid_target, key(4.3, "Tab"), key(4.6, "Tab"), key(4.9, "Enter"),
            ], until=8, size="1440x900", theme="dark", snap=snapshot("dark-1440-success"))
            self.expect_rendered(success, key="tunnel-test-success")
            self.assertEqual(set(json.loads(trust_store.read_bytes())), {f"127.0.0.1:{port}"})
            trusted = trust_store.read_bytes()

            failure = self.replay([
                *entry, tap(2.4, "tunnel-ssh-test-rejected"),
                *valid_target, tap(4.4, "tunnel-test-run"),
            ], until=8, size="960x640", snap=snapshot("light-960-failure"))
            self.expect_rendered(failure, key="tunnel-test-error")
            self.assertFalse(visible(failure, key="tunnel-test-success"))
            self.assertEqual(trust_store.read_bytes(), trusted)

            # A listening socket that never speaks SSH keeps the real probe pending.
            with socket.socket() as stalled:
                stalled.bind(("127.0.0.1", 0))
                stalled.listen()
                rows = json.loads(initial_catalog)
                rows[0]["ssh"]["port"] = stalled.getsockname()[1]
                catalog.write_text(json.dumps(rows))
                running = self.replay([
                    *open_probe, *valid_target, tap(4.2, "tunnel-test-run"), key(5, "Escape"),
                ], until=6, size="960x640")
                self.expect_rendered(running, key="tunnel-test-dialog")
                self.expect_rendered(running, text="Testing…")
                self.assertEqual(trust_store.read_bytes(), trusted)
            catalog.write_bytes(initial_catalog)

            close = self.replay([
                *open_probe, tap(3.8, "tunnel-test-close"),
            ], until=4.8, size="1440x900", theme="dark")
            self.assertFalse(visible(close, key="tunnel-test-dialog"))
            self.assertTrue(any(element.get("focused") and element.get("key") == "tunnel-ssh-test-allowed"
                                for element in close["elements"]))
            self.assertEqual(catalog.read_bytes(), initial_catalog)
            self.assertEqual(self.store.read_bytes(), initial_connections)
