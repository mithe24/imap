[script]
dev:
    python3 -m http.server 3000 &
    http_pid=$!
    trap 'kill $http_pid 2>/dev/null; wait $http_pid 2>/dev/null' EXIT INT TERM

    watchexec -w src -w Cargo.toml -w Cargo.lock -- \
        wasm-pack build --target web
