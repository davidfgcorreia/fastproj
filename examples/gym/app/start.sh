#!/bin/sh
# Starts the thin version with a database of its own, which is gone when it stops. PORT is 7760 unless you say otherwise.
cd "$(dirname "$0")" || exit 1
name=fastproj-gym-app-${PORT:-7760}
trap 'podman rm -f "$name" >/dev/null 2>&1' EXIT
trap 'exit 0' INT TERM
podman run -d --rm --name "$name" --cpus "${CPUS:-2}" --memory "${MEMORY:-512m}" --pull never -e POSTGRES_PASSWORD=check -p 127.0.0.1::5432 docker.io/library/postgres:18-alpine >/dev/null || exit 1
DB_PORT=$(podman port "$name" 5432 | sed 's/.*://'); export DB_PORT
for _ in $(seq 600); do podman exec "$name" pg_isready -q -h 127.0.0.1 && break; sleep 0.1; done
bun server.ts &
app=$!
trap 'kill $app; exit 0' INT TERM
wait $app
