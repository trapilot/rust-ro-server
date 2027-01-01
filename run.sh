#!/usr/bin/env bash
set -e

git pull --ff-only

[ -f config.json ] || cp config.template.json config.json

DATABASE_PASSWORD=ragnarok cargo run --package server --bin server
