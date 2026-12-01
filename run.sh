#!/usr/bin/env bash
set -e

git pull --ff-only

DATABASE_PASSWORD=ragnarok cargo run --package server --bin server
