# saas-idea-generator

Personal Android reading of the canonical Article library. The phone talks to a headless backend over HTTPS with the phone token. Markdowner stays on the admitting PC.

## Backend

The backend listens on localhost. A reverse proxy terminates HTTPS and redirects HTTP to HTTPS. The VPN administers the server.

```bash
export KNOWLEDGE_PHONE_TOKEN=...
export KNOWLEDGE_UPLOAD_TOKEN=...
knowledge serve --config config/settings.production.yaml --bind 127.0.0.1:8787
```

Tokens live in the environment, outside the repo and outside the Article library. Replace a leaked token by changing that environment value and restarting the backend.

## Admitting PC

Markdowner does not call the server. After a run, a separate upload step sends newly admitted Articles:

```bash
knowledge markdowner
knowledge upload-articles
```

`upload-articles` with no paths reads `last-admitted.json` from the Markdowner state directory. An empty admit skips upload. Store the upload origin in `upload-origin.txt` and the upload token in `upload-token.txt` in that same state directory. Markdowner itself stays unaware of the server.

## Phone

Build the Android app with the platform WebView:

```bash
dx build --platform android --package saas-idea-generator --features mobile
```

On Sync, enter the HTTPS origin and paste the phone token once. Opening the app pulls when the backend answers. A failed pull keeps the last offline copy.
