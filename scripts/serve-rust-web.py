#!/usr/bin/env python3
"""Serve a Dioxus Web bundle with history-route fallback to index.html."""

import argparse
import os
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit


class RustWebHandler(SimpleHTTPRequestHandler):
    def send_head(self):
        requested_path = Path(self.translate_path(urlsplit(self.path).path))
        if not requested_path.exists() and not requested_path.suffix:
            self.path = "/index.html"
        return super().send_head()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=int(os.environ.get("PORT", "4174")))
    args = parser.parse_args()

    handler = lambda *handler_args, **handler_kwargs: RustWebHandler(
        *handler_args, directory=str(args.directory), **handler_kwargs
    )
    server = ThreadingHTTPServer((args.host, args.port), handler)
    print(f"Serving {args.directory} at http://{args.host}:{args.port}/", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
