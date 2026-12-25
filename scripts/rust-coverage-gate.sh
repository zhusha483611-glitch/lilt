#!/usr/bin/env bash
# The Rust coverage gate is intentionally fail closed.  LLVM coverage reports
# regions, not source-level Rust statements; a report with no statement
# collector can never satisfy the four-dimensional contract in
# docs/coverage/RUST-COVERAGE-CONTRACT.md.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
THRESHOLDS_FILE="$ROOT_DIR/.coverage-thresholds.json"
MANIFEST_FILE="$ROOT_DIR/Cargo.toml"
FIXTURES_ROOT="$ROOT_DIR/docs/coverage/fixtures"

readonly EXIT_COVERAGE_FAILED=1
readonly EXIT_BLOCKED=2
readonly EXIT_SETUP_FAILED=3
readonly EXIT_FIXTURE_INVALID=4

output_path=""
fixture_path=""

usage() {
  cat <<'USAGE'
Usage: bash scripts/rust-coverage-gate.sh [--output PATH] [--fixture DIR]
       bash scripts/rust-coverage-gate.sh --self-test

Runs the native Desktop Rust coverage gate using a credible LLVM coverage
instrument when one is installed.  --fixture validates fixture descriptors
before attempting the gate; it never changes the threshold file.  --self-test
runs shell/JSON checks only and never invokes Cargo or coverage instrumentation.
USAGE
}

fail_usage() {
  printf 'rust-coverage-gate: %s\n' "$1" >&2
  usage >&2
  exit "$EXIT_SETUP_FAILED"
}

while (($# > 0)); do
  case "$1" in
    --output)
      (($# >= 2)) || fail_usage '--output requires a path'
      output_path="$2"
      shift 2
      ;;
    --fixture)
      (($# >= 2)) || fail_usage '--fixture requires a directory'
      fixture_path="$2"
      shift 2
      ;;
    --self-test)
      self_test=true
      shift
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      fail_usage "unknown argument: $1"
      ;;
  esac
done

if [[ "${self_test:-false}" == true && ( -n "$fixture_path" || -n "$output_path" ) ]]; then
  fail_usage '--self-test cannot be combined with --fixture or --output'
fi

emit_json() {
  local json="$1"

  if [[ -n "$output_path" ]]; then
    mkdir -p "$(dirname "$output_path")"
    printf '%s\n' "$json" >"$output_path"
  fi

  printf '%s\n' "$json"
}

human_summary() {
  local json="$1"
  local status error_code tool_name tool_version target features metric
  status=$(jq -r '.status // "unknown"' <<<"$json")
  error_code=$(jq -r '.error_code // empty' <<<"$json")
  tool_name=$(jq -r '.tool.name // "unavailable"' <<<"$json")
  tool_version=$(jq -r '.tool.version // "unavailable"' <<<"$json")
  target=$(jq -r '.target.triple // "unavailable"' <<<"$json")
  features=$(jq -r '(.target.features // []) | join(",")' <<<"$json")
  if [[ -n "$error_code" ]]; then
    printf 'rust-coverage-gate: status=%s error=%s\n' "$status" "$error_code" >&2
  else
    printf 'rust-coverage-gate: status=%s\n' "$status" >&2
  fi
  printf 'target=%s features=%s tool=%s version=%s\n' "$target" "${features:-none}" "$tool_name" "$tool_version" >&2

  for metric in lines branches functions statements; do
    if jq -e ".metrics.$metric != null" <<<"$json" >/dev/null 2>&1; then
      jq -r --arg metric "$metric" '.metrics[$metric] | "\($metric): \(.covered // "unavailable")/\(.total // "unavailable") (\(.percent // "unavailable")%) threshold=\(.threshold // "unavailable") status=\(.status // "unavailable")"' <<<"$json" >&2
    fi
  done

  jq -r '.blockers[]? | "blocker: \(.code): \(.reason)"' <<<"$json" >&2
}

finish() {
  local json="$1"
  local exit_code="$2"
  human_summary "$json"
  emit_json "$json"
  exit "$exit_code"
}

base_report() {
  local status="$1"
  local error_code="$2"
  local tool_name="$3"
  local tool_version="$4"
  local target_triple="$5"
  local cfg_json="$6"

  jq -cn \
    --arg schema 'sollin.rust-coverage.v1' \
    --arg status "$status" \
    --arg error_code "$error_code" \
    --arg tool_name "$tool_name" \
    --arg tool_version "$tool_version" \
    --arg target "$target_triple" \
    --argjson cfg "$cfg_json" \
    --argjson lines_threshold "$threshold_lines" \
    --argjson branches_threshold "$threshold_branches" \
    --argjson functions_threshold "$threshold_functions" \
    --argjson statements_threshold "$threshold_statements" \
    '{
      schema: $schema,
      status: $status,
      error_code: (if $error_code == "" then null else $error_code end),
      tool: {name: $tool_name, version: (if $tool_version == "" then null else $tool_version end)},
      target: {
        triple: (if $target == "" then null else $target end),
        features: ["desktop"],
        no_default_features: true,
        cfg: $cfg
      },
      scope: {
        include: ["src/**/*.rs"],
        exclude: ["tests/**", "docs/coverage/fixtures/**", "target/**", "external dependencies", "generated build artifacts"]
      },
      thresholds: {
        lines: $lines_threshold,
        branches: $branches_threshold,
        functions: $functions_threshold,
        statements: $statements_threshold
      },
      metrics: {
        lines: {covered: null, total: null, percent: null, threshold: $lines_threshold, status: "unavailable"},
        branches: {covered: null, total: null, percent: null, threshold: $branches_threshold, status: "unavailable"},
        functions: {covered: null, total: null, percent: null, threshold: $functions_threshold, status: "unavailable"},
        statements: {covered: null, total: null, percent: null, threshold: $statements_threshold, status: "unavailable", reason: "No source-level statement collector is configured; LLVM regions are diagnostic-only and are not statements."}
      },
      excluded_cfg: [
        {expr: "target_arch = \"wasm32\"", files: ["src/**/*.rs"], reason: "Web/WASM requires a separate runnable coverage collector."},
        {expr: "target_os = \"windows\" or target_os = \"macos\"", files: ["src/**/*.rs"], reason: "Platform-specific cfg branches are not covered by this native target run."}
      ],
      unmeasured_cfg: ["web", "windows", "macos"],
      diagnostics: [],
      blockers: []
    }'
}

threshold_lines=''
threshold_branches=''
threshold_functions=''
threshold_statements=''

if ! command -v jq >/dev/null 2>&1; then
  printf 'rust-coverage-gate: status=setup_failed error=json_tool_unavailable\n' >&2
  printf 'blocker: json_tool_unavailable: jq is required to validate threshold and fixture JSON; install jq and rerun.\n' >&2
  printf '%s\n' '{"schema":"sollin.rust-coverage.v1","status":"setup_failed","error_code":"json_tool_unavailable","blockers":[{"code":"json_tool_unavailable","reason":"jq is required to validate .coverage-thresholds.json and fixture descriptors. Install jq and rerun this gate."}],"metrics":{}}'
  exit "$EXIT_SETUP_FAILED"
fi

if [[ ! -f "$THRESHOLDS_FILE" ]]; then
  report=$(jq -cn \
    --arg schema 'sollin.rust-coverage.v1' \
    --arg reason "threshold_config_invalid: missing $THRESHOLDS_FILE" \
    '{schema: $schema, status: "setup_failed", error_code: "threshold_config_invalid", blockers: [{code: "threshold_config_invalid", reason: $reason}], metrics: {}}')
  finish "$report" "$EXIT_SETUP_FAILED"
fi

parse_thresholds() {
  jq -ce '
  .thresholds
  | if type != "object" then error("thresholds must be an object") else . end
  | . as $t
  | if (["lines", "branches", "functions", "statements"] | all(.[]; . as $k | ($t | has($k)))) | not
    then error("thresholds must contain lines, branches, functions, statements")
    else .
    end
  | if (["lines", "branches", "functions", "statements"] | all(.[];
      . as $k | ($t[$k] | type == "number" and isfinite and . >= 0 and . <= 100)))
    then {lines: $t.lines, branches: $t.branches, functions: $t.functions, statements: $t.statements}
    else error("thresholds must be finite numbers in the range 0..100")
  end
' 2>/dev/null
}

threshold_contents=$(cat "$THRESHOLDS_FILE")
threshold_json=''
if ! threshold_json=$(parse_thresholds <<<"$threshold_contents"); then
  report=$(jq -cn \
    --arg schema 'sollin.rust-coverage.v1' \
    --arg reason 'threshold_config_invalid: expected finite thresholds.lines, thresholds.branches, thresholds.functions and thresholds.statements numbers in the range 0..100' \
    '{schema: $schema, status: "setup_failed", error_code: "threshold_config_invalid", blockers: [{code: "threshold_config_invalid", reason: $reason}], metrics: {}}')
  finish "$report" "$EXIT_SETUP_FAILED"
fi

threshold_lines=$(jq -r '.lines' <<<"$threshold_json")
threshold_branches=$(jq -r '.branches' <<<"$threshold_json")
threshold_functions=$(jq -r '.functions' <<<"$threshold_json")
threshold_statements=$(jq -r '.statements' <<<"$threshold_json")

validate_fixture_descriptor() {
  local descriptor="$1"
  local fixture_dir source tests
  fixture_dir=$(dirname "$descriptor")

  [[ -f "$descriptor" ]] || {
    printf 'missing descriptor: %s\n' "$descriptor" >&2
    return 1
  }

  if ! jq -e '
      .schema == "sollin.rust-coverage-fixture.v1"
      and (.id | type == "string" and length > 0)
      and (.target | type == "string" and length > 0)
      and (.features | type == "array" and all(.[]; type == "string"))
      and (.source | type == "string" and length > 0)
      and (.tests | type == "string" and length > 0)
      and (.why | type == "string" and length > 0)
      and (.expected | type == "object")
      and (.expected.mode | . == "pass" or . == "fail")
      and (.expected.metric | . == "all" or . == "lines" or . == "branches" or . == "functions" or . == "statements")
      and (.expected.minimum | type == "number" and isfinite and . >= 0 and . <= 100)
      and (.expected.maximum | type == "number" and isfinite and . >= 0 and . <= 100)
      and (.expected.minimum <= .expected.maximum)
      and ((.expected.mode == "pass" and .expected.metric == "all") or (.expected.mode == "fail" and .expected.metric != "all"))
    ' "$descriptor" >/dev/null 2>&1; then
    printf 'fixture_invalid: descriptor schema failed: %s\n' "$descriptor" >&2
    return 1
  fi

  source=$(jq -r '.source' "$descriptor")
  tests=$(jq -r '.tests' "$descriptor")
  case "$source" in
    /*|../*|*/../*|*/..) printf 'fixture_invalid: unsafe source path: %s\n' "$source" >&2; return 1 ;;
  esac
  case "$tests" in
    /*|../*|*/../*|*/..) printf 'fixture_invalid: unsafe tests path: %s\n' "$tests" >&2; return 1 ;;
  esac
  [[ -f "$fixture_dir/$source" ]] || {
    printf 'fixture_invalid: source file missing: %s\n' "$fixture_dir/$source" >&2
    return 1
  }
  [[ -f "$fixture_dir/$tests" ]] || {
    printf 'fixture_invalid: tests file missing: %s\n' "$fixture_dir/$tests" >&2
    return 1
  }
  return 0
}

if [[ "${self_test:-false}" == true ]]; then
  invalid_threshold='{"thresholds":{"lines":100,"branches":100,"functions":100}}'
  invalid_type_threshold='{"thresholds":{"lines":"100","branches":100,"functions":100,"statements":100}}'
  invalid_range_threshold='{"thresholds":{"lines":100.1,"branches":100,"functions":100,"statements":100}}'

  if parse_thresholds <<<"$invalid_threshold" >/dev/null \
    || parse_thresholds <<<"$invalid_type_threshold" >/dev/null \
    || parse_thresholds <<<"$invalid_range_threshold" >/dev/null; then
    printf 'self-test failed: invalid threshold configuration was accepted\n' >&2
    exit "$EXIT_SETUP_FAILED"
  fi

  if ! parse_thresholds <<<"$threshold_contents" >/dev/null; then
    printf 'self-test failed: repository threshold configuration was rejected\n' >&2
    exit "$EXIT_SETUP_FAILED"
  fi

  parsed_thresholds=$(parse_thresholds <<<"$threshold_contents")
  for metric in lines branches functions statements; do
    if ! jq -e --arg metric "$metric" '.[$metric] == 100' <<<"$parsed_thresholds" >/dev/null; then
      printf 'self-test failed: thresholds.%s was not parsed as 100\n' "$metric" >&2
      exit "$EXIT_SETUP_FAILED"
    fi
  done

  expected_ids=(all-covered lines-missing branches-missing-arm functions-missing statements-missing)
  expected_metrics=(all lines branches functions statements)
  expected_modes=(pass fail fail fail fail)
  fixture_index=0
  for fixture_id in "${expected_ids[@]}"; do
    descriptor="$FIXTURES_ROOT/$fixture_id/fixture.json"
    if ! validate_fixture_descriptor "$descriptor"; then
      printf 'self-test failed: invalid fixture %s\n' "$fixture_id" >&2
      exit "$EXIT_FIXTURE_INVALID"
    fi
    actual_id=$(jq -r '.id' "$descriptor")
    actual_metric=$(jq -r '.expected.metric' "$descriptor")
    actual_mode=$(jq -r '.expected.mode' "$descriptor")
    if [[ "$actual_id" != "$fixture_id" ]]; then
      printf 'self-test failed: descriptor id %s did not match directory %s\n' "$actual_id" "$fixture_id" >&2
      exit "$EXIT_FIXTURE_INVALID"
    fi
    if [[ "$actual_metric" != "${expected_metrics[$fixture_index]}" || "$actual_mode" != "${expected_modes[$fixture_index]}" ]]; then
      printf 'self-test failed: fixture %s expects %s/%s, got %s/%s\n' \
        "$fixture_id" "${expected_modes[$fixture_index]}" "${expected_metrics[$fixture_index]}" "$actual_mode" "$actual_metric" >&2
      exit "$EXIT_FIXTURE_INVALID"
    fi
    if [[ "$fixture_id" == 'all-covered' ]]; then
      for metric in lines branches functions statements; do
        if ! jq -e --arg metric "$metric" --argjson threshold "$(jq -r --arg metric "$metric" '.[$metric]' <<<"$parsed_thresholds")" \
          '.expected.minimum >= $threshold' "$descriptor" >/dev/null; then
          printf 'self-test failed: all-covered minimum is below thresholds.%s\n' "$metric" >&2
          exit "$EXIT_FIXTURE_INVALID"
        fi
      done
    else
      threshold=$(jq -r --arg metric "$actual_metric" '.[$metric]' <<<"$parsed_thresholds")
      if ! jq -e --argjson threshold "$threshold" '.expected.maximum < $threshold' "$descriptor" >/dev/null; then
        printf 'self-test failed: %s maximum is not below its %s threshold\n' "$fixture_id" "$actual_metric" >&2
        exit "$EXIT_FIXTURE_INVALID"
      fi
    fi
    fixture_index=$((fixture_index + 1))
  done

  printf 'rust-coverage-gate self-test: threshold schema/range checks and 5 fixture descriptors passed (shell/JSON only; no Cargo or coverage instrumentation run).\n'
  exit 0
fi

target_triple=''
if command -v rustc >/dev/null 2>&1; then
  target_triple=$(rustc -vV 2>/dev/null | sed -n 's/^host: //p' | head -n 1 || true)
fi

cfg_json='[]'
if [[ -n "$target_triple" ]] && command -v rustc >/dev/null 2>&1; then
  cfg_lines=$(rustc --print cfg --target "$target_triple" 2>/dev/null || true)
  if [[ -n "$cfg_lines" ]]; then
    cfg_json=$(printf '%s\n' "$cfg_lines" | jq -Rsc 'split("\n") | map(select(length > 0))')
  fi
fi

if [[ ! -f "$MANIFEST_FILE" ]]; then
  report=$(jq -cn \
    --arg schema 'sollin.rust-coverage.v1' \
    --arg reason "setup_failed: missing Rust manifest $MANIFEST_FILE" \
    '{schema: $schema, status: "setup_failed", error_code: "manifest_missing", blockers: [{code: "manifest_missing", reason: $reason}], metrics: {}}')
  finish "$report" "$EXIT_SETUP_FAILED"
fi

tool_name=''
tool_version=''
tool_command=''

if command -v cargo-llvm-cov >/dev/null 2>&1; then
  tool_version=$(cargo-llvm-cov --version 2>/dev/null || true)
  if [[ -n "$tool_version" ]]; then
    tool_name='cargo-llvm-cov'
    tool_command='cargo-llvm-cov'
  fi
fi

if [[ -z "$tool_name" ]] && command -v grcov >/dev/null 2>&1; then
  tool_version=$(grcov --version 2>/dev/null || true)
  if [[ -n "$tool_version" ]]; then
    tool_name='grcov'
    tool_command='grcov'
  fi
fi

fixture_descriptors=()
if [[ -n "$fixture_path" ]]; then
  if [[ ! -d "$fixture_path" ]]; then
    report=$(jq -cn \
      --arg schema 'sollin.rust-coverage.v1' \
      --arg reason "fixture_invalid: directory does not exist: $fixture_path" \
      '{schema: $schema, status: "setup_failed", error_code: "fixture_invalid", blockers: [{code: "fixture_invalid", reason: $reason}], metrics: {}}')
    finish "$report" "$EXIT_FIXTURE_INVALID"
  fi

  while IFS= read -r descriptor; do
    fixture_descriptors+=("$descriptor")
  done < <(find "$fixture_path" -type f -name fixture.json -print | sort)

  if ((${#fixture_descriptors[@]} == 0)); then
    report=$(jq -cn \
      --arg schema 'sollin.rust-coverage.v1' \
      --arg reason "fixture_invalid: no fixture.json descriptors found under $fixture_path" \
      '{schema: $schema, status: "setup_failed", error_code: "fixture_invalid", blockers: [{code: "fixture_invalid", reason: $reason}], metrics: {}}')
    finish "$report" "$EXIT_FIXTURE_INVALID"
  fi

  for descriptor in "${fixture_descriptors[@]}"; do
    if ! validate_fixture_descriptor "$descriptor"; then
      report=$(jq -cn \
        --arg schema 'sollin.rust-coverage.v1' \
        --arg descriptor "$descriptor" \
        '{schema: $schema, status: "setup_failed", error_code: "fixture_invalid", blockers: [{code: "fixture_invalid", reason: ("Fixture descriptor failed schema or file checks: " + $descriptor)}], metrics: {}}')
      finish "$report" "$EXIT_FIXTURE_INVALID"
    fi
  done
fi

if [[ -z "$tool_name" ]]; then
  blocker_reason='No credible Rust coverage instrument is installed (cargo llvm-cov/cargo-llvm-cov or grcov). Install and pin cargo-llvm-cov or grcov, then rerun this gate. The four-dimensional gate remains blocked; no coverage metric is reported as passed.'
  report=$(base_report 'blocked' 'tool_unavailable' 'unavailable' '' "$target_triple" "$cfg_json")
  report=$(jq --arg reason "$blocker_reason" --arg fixture_count "${#fixture_descriptors[@]}" \
    '.blockers += [{code: "tool_unavailable", reason: $reason, owner: "quality-coverage", resume_condition: "Install a credible cargo-llvm-cov or grcov instrument and rerun; source-level statements still require an independent collector."}] | .fixture = {requested: ($fixture_count|tonumber), status: (if ($fixture_count|tonumber) > 0 then "blocked" else "not_requested" end)}' <<<"$report")
  finish "$report" "$EXIT_BLOCKED"
fi

# The instrument may produce LLVM lines/branches/functions, but it does not
# produce source-level Rust statements.  Keep the gate blocked even when the
# tool is present.  This branch is intentionally not a success fallback.
if [[ -n "$fixture_path" ]]; then
  blocker_reason='Fixture execution is blocked because no source-level statement collector is configured. LLVM regions are diagnostic-only and cannot be renamed to statements. A collector and the statements-missing fixture evidence are required before fixture results may be accepted.'
else
  blocker_reason='No source-level Rust statement collector is configured. LLVM regions are diagnostic-only and are not statements; install or provide a collector with stable statement IDs, source spans, target/cfg identity, and execution counts before the four-dimensional gate can pass.'
fi

report=$(base_report 'blocked' 'metric_unavailable' "$tool_name" "$tool_version" "$target_triple" "$cfg_json")
report=$(jq --arg reason "$blocker_reason" --arg command "$tool_command" --arg fixture_count "${#fixture_descriptors[@]}" \
  '.tool.command = $command
   | .blockers += [{code: "metric_unavailable", metric: "statements", reason: $reason, owner: "quality-coverage", resume_condition: "Provide an independently validated source-level statement collector and pass statements-missing fixture evidence."}]
   | .fixture = {requested: ($fixture_count|tonumber), status: (if ($fixture_count|tonumber) > 0 then "blocked" else "not_requested" end)}' <<<"$report")
finish "$report" "$EXIT_BLOCKED"
