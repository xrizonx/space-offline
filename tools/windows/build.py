#!/usr/bin/env python3
"""Manual, offline Windows x64 workspace build; never installs dependencies."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-pc-windows-msvc"
SPEC = importlib.util.spec_from_file_location("windows_build_receipt", Path(__file__).with_name("build_receipt.py"))
receipt = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(receipt)
LEASE_SPEC = importlib.util.spec_from_file_location("windows_build_lease", Path(__file__).with_name("build_lease.py"))
lease = importlib.util.module_from_spec(LEASE_SPEC)
LEASE_SPEC.loader.exec_module(lease)


def run(args, cwd=ROOT):
    subprocess.run(args, cwd=cwd, check=True)


def check_toolchain(out, report):
    """Fail early on a missing Rust target or MSVC linker, before workspace build."""
    for tool in ("rustc", "cargo"):
        run([tool, "-V"])
        report.data[tool] = receipt.command_text([tool, "-V"], ROOT)
    with tempfile.TemporaryDirectory(prefix="toolchain-", dir=out) as tmp:
        source = Path(tmp) / "probe.rs"
        exe = Path(tmp) / "probe.exe"
        source.write_text("fn main() {}\n", encoding="utf-8")
        run(["rustc", "--target", TARGET, str(source), "-o", str(exe)])
        if not exe.is_file():
            raise RuntimeError("MSVC toolchain did not produce a probe executable")
        run([str(exe)])


def python_tests():
    # Fail quickly on syntax regressions in every native Windows script.
    for path in sorted((ROOT / "tools/windows").glob("*.py")):
        compile(path.read_bytes(), str(path), "exec")
    print("PASS: Windows Python source syntax checks", flush=True)
    for test in ("test_launcher.py", "test_smoke.py", "test_isolation.py",
                 "test_registry.py", "test_build_receipt.py", "test_package.py", "test_bundle_validation.py", "test_listener.py", "test_client_setup.py", "test_content_dependencies.py", "test_portrait_library.py", "test_client_contracts.py"):
        run([sys.executable, "-I", str(ROOT / "tools/windows" / test)])
    for test in ("test_content.py", "test_check_deps.py"):
        run([sys.executable, "-I", str(ROOT / "tools" / test)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--registry", type=Path, default=ROOT / "out/windows-registry")
    parser.add_argument("--registry-source", type=Path, help="stage approved crates from an exported registry first")
    parser.add_argument("--jobs", type=int, default=min(4, os.cpu_count() or 1))
    parser.add_argument("--test", action="store_true", help="also run the workspace tests")
    parser.add_argument("--preview", action="store_true", help="development preview with targeted tests and smokes")
    parser.add_argument("--targeted", action="store_true", help="short Windows regression cycle; no release or full suite")
    parser.add_argument("--python-only", action="store_true", help="run synthetic tooling tests without a native toolchain")
    parser.add_argument("--smoke", action="store_true", help="run isolated server lifecycle smoke test")
    parser.add_argument("--smoke-controls", action="store_true", help="run private Windows controls smoke test")
    args = parser.parse_args()
    if sys.version_info < (3, 11):
        parser.error("Python 3.11 or newer required")
    if args.preview:
        if args.test or args.targeted or args.python_only:
            parser.error("--preview is a separate development build mode")
        args.smoke = args.smoke_controls = True
    if args.targeted and (args.test or args.smoke or args.smoke_controls):
        parser.error("--targeted cannot be combined with full tests or release smokes")
    if args.python_only:
        if args.registry_source or args.test or args.targeted or args.smoke or args.smoke_controls:
            parser.error("--python-only cannot be combined with build/test/smoke options")
        try:
            python_tests()
            print("PASS: synthetic Python tests only (no native build receipt)")
            return 0
        except (OSError, subprocess.SubprocessError):
            return 1
    if os.name != "nt":
        parser.error("run on Windows with the MSVC Rust toolchain")
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    out = ROOT / "out/windows-build"
    try:
        with lease.hold(out):
            return native_build(args, out)
    except (OSError, RuntimeError) as exc:
        print("Windows build refused:", exc, file=sys.stderr)
        return 1


def native_build(args, out):
    registry = args.registry.absolute()
    report = receipt.Receipt(out / "reports", ROOT, TARGET, {
        "registry": True, "toolchain": True, "target_dependency_check": True, "workspace_check": True, "release_build": not args.targeted,
        "private_acl_tests": args.test, "bot_control_tests": args.test or args.preview,
        "targeted_tests": args.targeted or args.preview,
        "workspace_tests": args.test, "python_tests": args.test or args.targeted or args.preview,
        "server_smoke": args.smoke, "controls_smoke": args.smoke_controls,
        "binary_hashes": not args.targeted, "native_launcher_smoke": not args.targeted,
        "native_launcher_unit": args.test or args.targeted or args.preview,
    })
    print("Build receipt:", report.path, flush=True)
    try:
        report.data["build_mode"] = ("development-preview" if args.preview else
                                     "targeted" if args.targeted else
                                     "qualification" if args.test else "build")
        if args.test or args.targeted or args.preview:
            report.step("python_tests", python_tests)
        def registry_check():
            if args.registry_source is not None:
                run([sys.executable, "-I", str(ROOT / "tools/windows/prepare_registry.py"),
                     "--source", str(args.registry_source), "--destination", str(registry)])
            if not registry.is_dir():
                raise RuntimeError("missing verified distro registry; see docs/guides/windows11.md")
            run([sys.executable, "-I", str(ROOT / "tools/windows/prepare_registry.py"),
                 "--check", "--destination", str(registry)])
        report.step("registry", registry_check)
        report.step("toolchain", lambda: check_toolchain(out, report))
        config = out / "registry.toml"
        config.write_text("[source.distro]\ndirectory = " +
                          json.dumps(registry.as_posix(), ensure_ascii=False) +
                          "\n[net]\noffline = true\n", encoding="utf-8")
        common = ["cargo", "--config", str(config)]
        flags = ["--locked", "--offline", "--workspace", "--target", TARGET,
                 "--target-dir", str(out), "--jobs", str(args.jobs)]
        # Check the approved randomness dependency on the requested target
        # first. Never relax the lockfile or replace a failed crate.
        report.step("target_dependency_check", lambda: run(
            common + ["check", "--locked", "--offline", "-p", "eve-crypto", "--target", TARGET,
                      "--target-dir", str(out), "--jobs", str(args.jobs)], ROOT / "server"))
        # Type-check binaries, libraries, examples and test targets before spending
        # minutes on optimized codegen. Keep the release and test gates too.
        report.step("workspace_check", lambda: run(common + ["check", "--all-targets"] + flags, ROOT / "server"))
        if args.test or args.targeted or args.preview:
            focused = [flag for flag in flags if flag != "--workspace"]
            # Check the global clock guard immediately, then run every native
            # launcher unit before the longer server simulation tests.
            run(common + ["test", "-p", "eve-server", "--lib"] + focused +
                ["--", "--exact", "game_clock::clock::tests::every_time_source_is_sanctioned"], ROOT / "server")
            report.step("native_launcher_unit", lambda: run(
                common + ["test", "-p", "eve-server", "--bin", "eve-launcher"] + focused, ROOT / "server"))
        if args.targeted or args.preview:
            def targeted_tests():
                focused = [flag for flag in flags if flag != "--workspace"]
                failed = []
                # Run all twelve reported failures, plus the previously
                # failing private ACL suite, without repeating 47 minutes
                # of successful bot scenarios.
                expected = (
                    "private_acl::tests::expanded_file_acl_is_refused_before_any_secret_write",
                    "private_acl::tests::legacy_accounts_require_verified_private_file",
                    "private_acl::tests::powershell_encoding_is_utf16le_base64",
                    "private_acl::tests::private_files_and_exclusive_directory_lease",
                    "private_acl::tests::private_git_guard_is_required_and_control_repo_is_refused",
                    "skill_queue::skill_training_tests::saved_queue_notifies_client_and_selection_reports_training",
                    "admin_web::tests::production_dashboard_refuses_dev_bot_actions_before_enqueue",
                    "npc::tests::law_slim_does_not_mark_neutral_pilots_as_pirate_targets",
                    "concord::tests::checkpoints_stand_at_every_gate_by_security",
                    "account_book::tests::production_bot_identity_is_player_only_and_never_reuses_accounts",
                    "account_book::tests::first_local_admin_is_opt_in_and_only_first_human",
                    "bot_control::tests::production_commands_are_bounded_and_no_worker_creates_no_account",
                    "account_book::tests::reuse_production_bot_preserves_character_and_rotates_secret",
                    "server::routine_local_disconnect_filter_keeps_real_errors",
                    "service::base::tests::agency_client_trace_keeps_frames_but_not_locals_or_exception_message",
                    "service::agents::pool_tests::agency_locator_attribute_matches_legacy_alias_for_every_row",
                    "service::agents::pool_tests::every_rowset_row_has_eleven_elements",
                    "appearance::tests::creator_data_survives_save_and_normalizes_renderer_fields",
                    "appearance::tests::rejects_non_row_constructor_and_bounds_batches",
                    "clock_probe::tests::a_cancel_scan_is_counted_and_the_sweep_reads_its_delta",
                    "content::tests::the_flat_root_is_the_fallback_and_a_note_names_the_expected_file",
                    "game_clock::clock::tests::every_time_source_is_sanctioned",
                    "gateway::tests::a_zero_window_and_many_requests_end_in_enhance_your_calm",
                    "population::tests::the_fixture_world_digest_is_pinned",
                    "push::coalesce_tests::a_partial_write_of_a_merged_frame_resumes_byte_identical",
                    "push::tests::a_partial_write_resumes_byte_identical",
                    "push::tests::a_stalled_peer_does_not_hold_up_its_neighbours",
                    "push::tests::a_stalled_peer_is_hung_up_and_overflow_still_disconnects",
                )
                unit = common + ["test", "-p", "eve-server", "--lib"] + focused
                listing = subprocess.run(unit + ["--", "--list"], cwd=ROOT / "server",
                                         check=True, stdout=subprocess.PIPE, text=True,
                                         encoding="utf-8", errors="strict").stdout
                discovered = {line.removesuffix(": test") for line in listing.splitlines()
                              if line.endswith(": test")}
                missing = sorted(set(expected) - discovered)
                if missing:
                    raise RuntimeError("Missing targeted unit tests: " + ", ".join(missing))
                print(f"Verified {len(expected)} targeted unit tests exist", flush=True)
                for name in expected:
                    try:
                        run(unit + ["--", "--exact", name], ROOT / "server")
                    except subprocess.CalledProcessError:
                        failed.append(name)
                try:
                    run(common + ["test", "-p", "eve-server", "--test", "loopback"] + focused, ROOT / "server")
                except subprocess.CalledProcessError:
                    failed.append("loopback")
                if failed:
                    raise RuntimeError("Targeted failures: " + ", ".join(failed))
            report.step("targeted_tests", targeted_tests)
            if args.targeted:
                report.finish(ROOT, True)
                print("PASS: targeted checks only; not a qualified release", flush=True)
                return 0
        if args.test:
            # Run the platform-specific security and previously failing
            # integration tests before the long release/full test sequence.
            focused = [flag for flag in flags if flag != "--workspace"]
            report.step("private_acl_tests", lambda: run(
                common + ["test", "-p", "eve-server", "--lib"] + focused + ["private_acl::tests"],
                ROOT / "server"))
        if args.test or args.preview:
            focused = [flag for flag in flags if flag != "--workspace"]
            report.step("bot_control_tests", lambda: run(
                common + ["test", "-p", "eve-bot", "--test", "bots"] + focused + ["bot_ctl::"],
                ROOT / "server"))
        report.step("release_build", lambda: run(common + ["build", "--release"] + flags, ROOT / "server"))
        binary = out / TARGET / "release"
        required = ["eve-offline-server.exe", "eve-server.exe", "eve-bots.exe",
                    "eve-dns.exe", "evecap.exe", "eve-launcher.exe"]
        def binaries():
            missing = [name for name in required if not (binary / name).is_file()]
            if missing:
                raise RuntimeError("missing binaries: " + ", ".join(missing))
            report.data["binaries"] = [receipt.hash_binary(binary / name) for name in required]
        report.step("binary_hashes", binaries)
        report.step("native_launcher_smoke", lambda: run([sys.executable, "-I", str(ROOT / "tools/windows/native_launcher_smoke.py"), str(binary / "eve-launcher.exe")]))
        print("Windows binaries:", binary)
        if args.smoke:
            report.step("server_smoke", lambda: run([sys.executable, "-I", str(ROOT / "tools/windows/smoke.py"),
                 "--binary", str(binary / "eve-offline-server.exe")]))
        if args.smoke_controls:
            report.step("controls_smoke", lambda: run([sys.executable, "-I", str(ROOT / "tools/windows/smoke_controls.py"),
                 "--binary", str(binary / "eve-offline-server.exe")]))
            report.step("production_admin_smoke", lambda: run([sys.executable, "-I", str(ROOT / "tools/windows/smoke_controls.py"),
                 "--binary", str(binary / "eve-offline-server.exe"), "--production"]))
        if args.test:
            # Report failures across test executables in one CI run, rather
            # than hiding later failures behind the first failed binary.
            report.step("workspace_tests", lambda: run(
                common + ["test", "--no-fail-fast"] + flags, ROOT / "server"))
        report.finish(ROOT, True)
        return 0
    except (OSError, subprocess.CalledProcessError, RuntimeError) as exc:
        report.finish(ROOT, False)
        print("Windows build failed:", exc, file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        report.finish(ROOT, False)
        return 130


if __name__ == "__main__":
    sys.exit(main())
