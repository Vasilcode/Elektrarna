#!/bin/sh
set -eu

if ! sha256sum -c node_modules/.docker-dependencies >/dev/null 2>&1; then
  echo 'Nameščam frontend odvisnosti po trenutnem package-lock.json.'
  dependencies=$(sha256sum package.json package-lock.json .npmrc)
  npm ci --ignore-scripts
  npm run prepare
  printf '%s\n' "$dependencies" > node_modules/.docker-dependencies
fi

exec npm run dev -- --host 0.0.0.0
