"""Parcels in Redis, or in memory when PARCEL_DB is not set."""
import json
import os
import subprocess

_memory = {}


def _redis(*args):
    db = os.environ["PARCEL_DB"]
    done = subprocess.run(["docker", "exec", db, "redis-cli", *args], check=True, capture_output=True, text=True)
    return done.stdout.strip()


def save(parcel):
    text = json.dumps(parcel)
    if "PARCEL_DB" in os.environ:
        _redis("SET", f"parcel:{parcel['id']}", text)
    else:
        _memory[parcel["id"]] = text


def load(parcel_id):
    text = _redis("GET", f"parcel:{parcel_id}") if "PARCEL_DB" in os.environ else _memory.get(parcel_id)
    return json.loads(text) if text else None
