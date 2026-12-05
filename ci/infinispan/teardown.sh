#!/usr/bin/env bash
# Stops the server setup.sh started.

set -euo pipefail

docker rm -f laravel-infinispan-test >/dev/null 2>&1 || true
