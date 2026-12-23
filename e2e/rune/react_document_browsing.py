#!/usr/bin/env python3
"""Run the React/Tauri MongoDB document-workbench journey on a disposable server."""

import argparse
from contextlib import closing
from pathlib import Path
import os
import socket
import subprocess
import tempfile
from time import monotonic, sleep

from pymongo import MongoClient
from pymongo.errors import ConnectionFailure


def free_port():
    with closing(socket.socket()) as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


def seed_fixture(client):
    first = client["rune_docs_a"]
    second = client["rune_docs_b"]
    first["browse_entry"].insert_one({"_id": "entry", "title": "open-collection"})
    first["orders"].insert_many([
        {"_id": "alpha", "title": "first-db-paid", "state": "paid"},
        {"_id": "beta", "title": "first-db-unpaid", "state": "unpaid"},
    ])
    second["orders"].insert_many([
        {"_id": "alpha", "title": "second-db-paid", "state": "paid"},
        {"_id": "beta", "title": "second-db-extra-paid", "state": "paid"},
    ])
    first["customers"].insert_one({"_id": "alpha", "name": "first-db-customer"})
    second["customers"].insert_one({"_id": "alpha", "name": "second-db-customer"})


def wait_for_server(client, server):
    deadline = monotonic() + 25
    while True:
        try:
            client.admin.command("ping")
            return
        except ConnectionFailure:
            if server.poll() is not None:
                raise RuntimeError("the isolated MongoDB server exited before binding")
            if monotonic() >= deadline:
                raise TimeoutError("the isolated MongoDB server did not become ready")
            sleep(0.1)


def verify_fixture(client):
    first = client["rune_docs_a"]["orders"]
    second = client["rune_docs_b"]["orders"]
    assert first.count_documents({}) == 1, "the confirmed delete should remove only rune_docs_a.alpha"
    assert first.find_one({"_id": "alpha"}) is None
    assert first.find_one({"_id": "beta"})["title"] == "first-db-unpaid"
    assert second.count_documents({}) == 2
    assert second.find_one({"_id": "alpha"})["title"] == "second-db-paid"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mongod", required=True, type=Path)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--wd-port", type=int, default=45518)
    args = parser.parse_args()
    mongod = args.mongod.resolve(strict=True)
    artifacts = args.artifacts.resolve()
    artifacts.mkdir(parents=True, exist_ok=True)

    mongo_port = free_port()
    with tempfile.TemporaryDirectory(prefix="datazen-react-docs-mongo-") as temp_dir:
        data_dir = Path(temp_dir) / "db"
        data_dir.mkdir()
        mongo_log = (artifacts / "mongod.log").open("wb")
        server = subprocess.Popen(
            [
                str(mongod),
                "--bind_ip", "127.0.0.1",
                "--port", str(mongo_port),
                "--dbpath", str(data_dir),
                "--quiet",
            ],
            stdout=mongo_log,
            stderr=subprocess.STDOUT,
        )
        try:
            client = MongoClient("127.0.0.1", mongo_port, serverSelectionTimeoutMS=500)
            wait_for_server(client, server)
            seed_fixture(client)
            client.close()

            environment = dict(os.environ)
            environment.update({
                "DATAZEN_MONGO_PORT": str(mongo_port),
                "DATAZEN_E2E_OBJECTS_ARTIFACT_DIR": str(artifacts),
                "DATAZEN_E2E_QUIET": "1",
                "DATAZEN_E2E_QUIET_CONCEAL": "1",
                "E2E_SKIP_SETUP": "1",
                "E2E_SKIP_TEARDOWN": "1",
                "E2E_SKIP_SHARED_FIXTURE_RESET": "1",
                "E2E_SKIP_WORKER_DATABASE": "1",
                "E2E_WD_PORT": str(args.wd_port),
            })
            command = [
                "node", "e2e/run.mjs", "--skip-build", "--spec",
                "./e2e/specs/document-browser-mongo.ts",
            ]
            e2e_log = artifacts / "react-document-browser-e2e.log"
            print(f"React/Tauri MongoDB headless journey on loopback port {mongo_port}", flush=True)
            with e2e_log.open("wb") as output:
                result = subprocess.run(command, stdout=output, stderr=subprocess.STDOUT, env=environment)
            lines = e2e_log.read_text(errors="replace").splitlines()
            print(f"E2E exit: {result.returncode}; log: {e2e_log}")
            print("\n".join(lines[-45:]))
            if result.returncode == 0:
                independent = MongoClient("127.0.0.1", mongo_port, serverSelectionTimeoutMS=2000)
                try:
                    verify_fixture(independent)
                finally:
                    independent.close()
                print("Independent MongoDB readback: passed")
            return result.returncode
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
            mongo_log.close()


if __name__ == "__main__":
    raise SystemExit(main())
