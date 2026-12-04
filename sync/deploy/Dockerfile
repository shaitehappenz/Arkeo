# Central Arkeo sync server. Pure stdlib Python — no pip install needed.
FROM python:3.12-slim

WORKDIR /app
# Only the files the server needs.
COPY synclib.py schema.sql server.py ./

# central.db + blobs live here (mount a volume); config is mounted read-only.
VOLUME ["/data"]
ENV PYTHONUNBUFFERED=1
EXPOSE 8787

CMD ["python", "server.py", "--config", "/config/server.config.json"]
