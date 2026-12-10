#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${JAVA_HOME:?Set JAVA_HOME to a JDK}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
cc -std=c11 -Wall -Wextra -Werror -O2 -shared -fPIC \
    -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" -Iinclude \
    android/pinarium/src/main/cpp/pinarium_jni.c -Ltarget/release \
    -Wl,--no-undefined -lpinarium -o "$out/libpinarium_jni.so"
javac -encoding UTF-8 -d "$out/classes" \
    android/pinarium/src/main/java/io/github/devalisina/pinarium/*.java android/tests/HostSmoke.java
LD_LIBRARY_PATH="$PWD/target/release:$out${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
    java -Xcheck:jni -Djava.library.path="$PWD/target/release:$out" -cp "$out/classes" HostSmoke
