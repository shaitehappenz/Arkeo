# Central Arkeo sync server. Pure stdlib Python — no pip install needed.
FROM python:3.12-slim

WORKDIR /app
# Only the files the server needs.
COPY synclib.py schema.sql server.py ./

# central.db + blobs live here (mount a volume); config is mounted read-only.
VOLUME ["/data"]
ENV PYTHONUNBUFFERED=1
EXPOSE 8787

# Token comes from the ARKEO_SYNC_TOKEN env var (a Fly secret), paths default to
# /data. docker-compose overrides this to use a mounted config file instead.
CMD ["python", "server.py"]
