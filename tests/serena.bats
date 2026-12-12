#!/usr/bin/env bats

setup() {
  launcher="$(cd "${BATS_TEST_DIRNAME:?}/.." && pwd -P)/mcp/serena.sh"
  fixture_home="${BATS_TEST_TMPDIR:?}/home with spaces"
  minimal_path=/usr/bin:/bin
  mkdir -p "$fixture_home/.local/bin"
  cat >"$fixture_home/.local/bin/serena" <<'STUB'
#!/bin/bash
printf 'CARGO_HOME=%s\n' "${CARGO_HOME:-}"
printf 'RUSTUP_HOME=%s\n' "${RUSTUP_HOME:-}"
printf 'PATH=%s\n' "$PATH"
printf 'SERENA_USAGE_REPORTING=%s\n' "$SERENA_USAGE_REPORTING"
printf '%s\n' "$@"
STUB
  chmod 755 "$fixture_home/.local/bin/serena"
}

make_toolchain() {
  local cargo_home=$1
  local rustup_home=$2
  mkdir -p "$cargo_home/bin" "$rustup_home"
  printf '#!/bin/bash\nexit 0\n' >"$cargo_home/bin/rustup"
  chmod 755 "$cargo_home/bin/rustup"
  : >"$rustup_home/settings.toml"
}

@test 'exposes the default XDG Rust toolchain from a minimal environment' {
  cargo_home="$fixture_home/.local/share/cargo"
  rustup_home="$fixture_home/.local/share/rustup"
  make_toolchain "$cargo_home" "$rustup_home"

  run env -i HOME="$fixture_home" PATH="$minimal_path" "$launcher"
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "CARGO_HOME=$cargo_home" ]
  [ "${lines[1]}" = "RUSTUP_HOME=$rustup_home" ]
  [ "${lines[2]}" = "PATH=$minimal_path:$cargo_home/bin" ]
  [ "${lines[3]}" = 'SERENA_USAGE_REPORTING=false' ]
  [ "${lines[4]}" = 'start-mcp-server' ]
  [ "${lines[5]}" = '--project-from-cwd' ]
  [ "${lines[6]}" = '--enable-web-dashboard=false' ]
  [ "${lines[7]}" = '--context=claude-code' ]
}

@test 'honors XDG_DATA_HOME and preserves the explicit Codex context' {
  data_home="$fixture_home/data"
  make_toolchain "$data_home/cargo" "$data_home/rustup"

  run env -i HOME="$fixture_home" PATH="$minimal_path" XDG_DATA_HOME="$data_home" \
    "$launcher" --context=codex
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "CARGO_HOME=$data_home/cargo" ]
  [ "${lines[1]}" = "RUSTUP_HOME=$data_home/rustup" ]
  [ "${lines[2]}" = "PATH=$minimal_path:$data_home/cargo/bin" ]
  [ "${lines[7]}" = '--context=codex' ]
  [ "${#lines[@]}" -eq 8 ]
}

@test 'preserves explicit Rust homes and the existing bin path' {
  cargo_home="$fixture_home/custom-cargo"
  rustup_home="$fixture_home/custom-rustup"
  make_toolchain "$cargo_home" "$rustup_home"
  make_toolchain "$fixture_home/.local/share/cargo" "$fixture_home/.local/share/rustup"
  toolchain_path="$cargo_home/bin:$minimal_path"

  run env -i HOME="$fixture_home" PATH="$toolchain_path" CARGO_HOME="$cargo_home" \
    RUSTUP_HOME="$rustup_home" "$launcher" --context codex
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = "CARGO_HOME=$cargo_home" ]
  [ "${lines[1]}" = "RUSTUP_HOME=$rustup_home" ]
  [ "${lines[2]}" = "PATH=$toolchain_path" ]
  [ "${lines[7]}" = '--context' ]
  [ "${lines[8]}" = 'codex' ]
  [ "${#lines[@]}" -eq 9 ]
}

@test 'leaves Rust environment unset without a toolchain' {
  run env -i HOME="$fixture_home" PATH="$minimal_path" "$launcher"
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = 'CARGO_HOME=' ]
  [ "${lines[1]}" = 'RUSTUP_HOME=' ]
  [ "${lines[2]}" = "PATH=$minimal_path" ]
}
