# parcel-api

Keeps parcels and what it costs to send them. Python 3, no packages. Data lives in Redis.

- `make test`: unit tests, no Docker.
- `make bbtest-v1`: the black-box suite against a real Redis in Docker, about a minute and a half.
