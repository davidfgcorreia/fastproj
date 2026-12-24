#!/bin/sh
# Tries the risky decisions on a PostgreSQL of its own, which is gone afterwards. Limited to 4 processors and 1 GB, or to CPUS and MEMORY.
cd "$(dirname "$0")" || exit 1
name=fastproj-gym-$$
trap 'podman rm -f "$name" >/dev/null 2>&1' EXIT INT TERM
podman run -d --rm --name "$name" --cpus "${CPUS:-4}" --memory "${MEMORY:-1g}" --pull never -e POSTGRES_PASSWORD=check -p 127.0.0.1::5432 docker.io/library/postgres:18-alpine >/dev/null || exit 1
PORT=$(podman port "$name" 5432 | sed 's/.*://'); export PORT
# The image starts the server once to set it up, and then again on the network.
for _ in $(seq 600); do podman exec "$name" pg_isready -q -h 127.0.0.1 && break; sleep 0.1; done
bun check.ts || exit 1
[ "$1" = "--load" ] || exit 0
podman exec "$name" psql -qU postgres -c "insert into class (id, gym_id, starts_at, places) select 100000 + n, 1, now() + interval '1 day', 20 from generate_series(1, 2000) n; insert into credit select 1, n, 100000 from generate_series(400, 5000) n; analyze"
echo '\set class random(100001, 102000)
\set member random(400, 5000)
select book(:class, :member);' | podman exec -i "$name" sh -c 'cat > /tmp/book.sql'
podman exec "$name" pgbench -n -U postgres -c 40 -j 4 -T 15 -f /tmp/book.sql postgres | grep -E "latency average|tps|failed" | tee load.txt
