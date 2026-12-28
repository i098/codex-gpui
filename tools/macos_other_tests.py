#!/usr/bin/env python3
import argparse
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import macos_guarded_tests as guarded

ROOT = Path(__file__).resolve().parent.parent
GUARD = 'cfg!(target_os = "macos")'
CRATE_GUARD = re.compile(r'#!\[cfg\(target_os\s*=\s*"macos"\)\]')
SKIP_MACRO = "skip_unless_macos!"
SKIP_NOTICE = re.compile(r"^skipped (\S+): the Metal replay requires macOS$", re.M)

EXCLUDED_OTHER_TESTS = {
    "account_availability::account_read_failure_uses_login_without_recovery_controls": (
        "#1805",
        "owned account read failure does not make the window signed out",
    ),
    "account_logout::logout_requires_confirmation_and_preserves_the_session_on_failure": (
        "#1803",
        "hosted VM logout dialog focus ring check fails",
    ),
    "account_logout::signin_checks::bedrock_restart_requires_warning_confirmation": (
        "#1803",
        "hosted VM hangs waiting for the Bedrock restart warning dialog",
    ),
    "f3c::primary_success_updates_the_model_and_remembers_the_announcement": (
        "#1644",
        "recorded primary model update write differs from the original",
    ),
    "s030::divider_drag_resizes_the_panel": (
        "#1803",
        "hosted VM divider drag does not resize the panel",
    ),
    "slash_commands::fork_from_here_uses_the_selected_server_boundary": (
        "#1803",
        "hosted VM hangs forking from the selected boundary",
    ),
    "approval_queue::approvals_queue_per_request_and_thread": (
        "#1803",
        "hosted VM hangs waiting for the approvals queue",
    ),
    "diff_context::full_file_context_expands_twenty_lines_and_collapses_to_the_patch": (
        "#1803",
        "hosted VM hangs expanding the full file context",
    ),
    "command_destinations::file_search_ignores_old_queries_and_opens_the_selected_file": (
        "#1803",
        "hosted VM hangs on file search",
    ),
    "command_destinations::a_detached_chat_keeps_its_backend_after_the_first_window_closes": (
        "#1803",
        "hosted VM hangs after closing the first window",
    ),
    "command_destinations::a_failed_file_read_does_not_enter_recent_files": (
        "#1803",
        "hosted VM hangs on a failed file read",
    ),
    "command_dispatch::recent_commands_follow_update_order_instead_of_sidebar_order": (
        "#1803",
        "hosted VM hangs opening recent commands",
    ),
    "f1a::tooltips_match_the_recording": (
        "#1803",
        "hosted VM hover pill rectangle differs from the recording",
    ),
    "files_panel::files_tab_matches_the_original": (
        "#1803",
        "hosted VM Files captures miss the pixel gate in four states",
    ),
    "git_revert_ui::control_opacity_matches_the_original_mac_renderer": (
        "#1803",
        "hosted VM control opacity pixel is 54 instead of 70",
    ),
    "git_revert_ui::inline_code_wraps_across_lines": (
        "#1803",
        "hosted VM draws zero inline code background rows instead of two",
    ),
    "git_revert_ui::source_selection_and_section_actions_reach_the_real_repository": (
        "#1803",
        "hosted VM section action click does not stage the edited file",
    ),
    "s003_sections::custom_section_more_less_and_collapse_follow_the_original": (
        "#1644",
        "recorded section adapter fails: Show more outside=3399 text=99.864%",
    ),
    "s007::markdown_blocks_match_original": (
        "#1644",
        "recorded markdown layout differs at 93.4%",
    ),
    "s011::selection_and_copy_match_the_original": (
        "#1644",
        "recorded selection pixel is 59 instead of 62",
    ),
    "s025::command_query_edits_match_the_original": (
        "#1644",
        "recorded queried edit pixel is 59 instead of 63",
    ),
    "slash_commands::memories_sets_the_open_chats_memory_mode_and_restores_a_refusal": (
        "#1805",
        "the /memo list starts with Thread memory instead of Memories",
    ),
    "slash_commands::normal_composer_worktree_owns_the_selected_checkout_and_restores_failed_drafts": (
        "#1805",
        "fails with No such file or directory (os error 2)",
    ),
    "slash_commands::temporary_chat_does_not_reuse_the_home_worktree_choice": (
        "#1805",
        "thread/start cwd differs from the temporary project path",
    ),
    "slash_commands::worktree_fork_keeps_the_source_transcript_and_cleans_up_a_refusal": (
        "#1805",
        "the source thread turns change after the fork",
    ),
    "f3c::changing_models_preserves_an_explicit_approval_choice": (
        "#1644",
        "recorded model approval adapter hangs waiting for the model dialog",
    ),
    "git_commit::native_branch_controls_preserve_drafts_and_protect_changes": (
        "#1803",
        "hosted VM hangs at the native branch controls",
    ),
    "terminal_states::home_terminal_shortcuts_preserve_the_shell_and_project_directory": (
        "#1803",
        "hosted VM hangs waiting for terminal shortcut state",
    ),
    "terminal_states::background_depth_retains_selection_scrollback_and_completed_output": (
        "#1803",
        "hosted VM click does not switch the side panel to Terminal",
    ),
    "terminal_states::completion_keeps_the_selected_buffer_when_other_commands_run": (
        "#1803",
        "hosted VM click does not switch the side panel to Terminal",
    ),
    "terminal_states::stop_failure_keeps_commands_and_allows_a_retry": (
        "#1803",
        "hosted VM click does not switch the side panel to Terminal",
    ),
    "f1c::shell_tab_boundaries_match_original": (
        "#1644",
        "recorded tab boundary ring pixel differs",
    ),
    "f1d::skip_link_moves_focus_to_content": (
        "#1644",
        "recorded skip link step 3 is missing its tooltip",
    ),
    "f1d::full_label_tooltip_requires_overflow": (
        "#1644",
        "recorded full label step 11 is missing its tooltip",
    ),
    "ms1::recorded_button_frames": (
        "#1644",
        "recorded button frames differ",
    ),
    "s003::projects_and_row_status_follow_the_original": (
        "#1644",
        "recorded sidebar project row status differs",
    ),
    "s003::activity_opens_running_chats_and_shortcut_restores_the_sidebar": (
        "#1644",
        "recorded active bell edge differs from the dark capture",
    ),
    "s004::sidebar_resize_and_toggle_match_original": (
        "#1644",
        "recorded sidebar resize and toggle differ",
    ),
    "s008::fenced_code_copy_and_urls_match_original": (
        "#1644",
        "recorded fenced code copy and URLs differ",
    ),
    "s018::add_menu_replay": (
        "#1644",
        "recorded add menu section count differs",
    ),
    "s018::add_tooltip_replay": (
        "#1644",
        "recorded add tooltip anchor differs",
    ),
    "s025_rank::ambiguous_queries_match_the_original_order": (
        "#1644",
        "recorded query n lists unexpected row Codex Micro",
    ),
    "s025_rank::pointer_and_keys_keep_the_recorded_result_selected": (
        "#1644",
        "recorded selected row pixel is 18 instead of 42",
    ),
    "s032::titlebar_drag_moves_the_window_but_its_buttons_do_not": (
        "#1803",
        "hosted VM drag on Forward produces two window moves instead of one",
    ),
    "server_requests::native_forms_send_typed_answers_and_cancel_without_accepting": (
        "#1805",
        "number steps did not preserve types or honor both bounds",
    ),
    "f1b::sidebar_focus_and_tooltips_match_original": (
        "#1644",
        "recorded sidebar focus and tooltip adapter fails",
    ),
    "ms2::recorded_sidebar_toggle": (
        "#1803",
        "hosted VM main x is 340.5 instead of recorded 330.28",
    ),
    "ms6a::switch_follows_recorded_tracks": (
        "#1644",
        "recorded switch tracks differ",
    ),
    "s001::unpin_then_archive_does_not_open_the_chat": (
        "#1803",
        "hosted VM Archive hover blend differs in channel 0",
    ),
    "s019::mention_list_replay": (
        "#1644",
        "recorded mention list heading is Apps instead of Files",
    ),
    "s020::mention_keys_chips_and_prompt_replay": (
        "#1803",
        "hosted VM mention list bottom edge differs",
    ),
    "s026::command_menu_groups_and_chat_search_match_the_original": (
        "#1644",
        "recorded command menu groups differ",
    ),
    "s037::task_row_hover_and_click_match_original": (
        "#1644",
        "recorded task row hover differs",
    ),
    "stream_fade::streamed_glyphs_follow_original_without_restarting_older_text": (
        "#1644",
        "recorded glyph alpha is 0.51 at 0 ms instead of 0",
    ),
    "stream_fade::unicode_suffix_and_decoded_markdown_keep_independent_glyph_ages": (
        "#1644",
        "recorded unicode glyph alpha assertion fails",
    ),
    "diff_comments::gutter_button_restores_its_fill_after_hover": (
        "#1803",
        "hosted VM gutter button pixel is 226 instead of 227",
    ),
    "diff_comments::gutter_comments_keep_ranges_and_support_edit_cancel_delete_and_send": (
        "#1803",
        "hosted VM click leaves the gutter comment editor absent",
    ),
    "fullscreen::fullscreen_controls_move_and_restore_without_losing_history": (
        "#1803",
        "hosted VM fullscreen back click stays on Settings",
    ),
    "git_settings::git_settings_native": (
        "#1803",
        "hosted VM settings interactions do not write the settings file",
    ),
    "git_settings::worktree_preferences_require_confirmation_and_preserve_the_saved_limit": (
        "#1803",
        "hosted VM settings interactions do not write the worktree settings file",
    ),
    "git_settings::worktree_tabs_remain_usable_after_scrolling": (
        "#1803",
        "hosted VM settings interactions do not write the settings file",
    ),
    "context_files::failed_send_restores_context_files_without_uploading_them": (
        "#1805",
        "context files restore to [] instead of the failed path",
    ),
    "queue_options::edit_moves_the_exact_draft_back_and_queues_it_in_place": (
        "#1803",
        "hosted VM hangs moving a queued draft back",
    ),
    "queue_options::retry_keeps_edited_images_skills_and_queue_position": (
        "#1803",
        "hosted VM hangs retrying an edited queued message",
    ),
    "queue_options::open_in_side_chat_runs_the_queued_message_in_its_own_conversation": (
        "#1805",
        "opening a side chat sends unallowed thread/turns/list and thread/goal/get requests",
    ),
    "s006::edit_reverts_before_resending": (
        "#1644",
        "recorded message edit adapter hangs",
    ),
    "s006::message_actions_match_original": (
        "#1644",
        "recorded message actions adapter times out on the Mac runner",
    ),
    "s006::failed_resend_preserves_both_drafts": (
        "#1644",
        "recorded failed resend adapter times out on the Mac runner",
    ),
    "s037::task_status_controls_persist_through_the_real_local_host": (
        "#1803",
        "hosted VM hangs on task status controls",
    ),
}


def other_test_files(root):
    tests_dir = root / "crates" / "app" / "tests"
    files = []
    for path in sorted(tests_dir.glob("*.rs")):
        text = path.read_text()
        if GUARD in text:
            continue
        if SKIP_MACRO in text or CRATE_GUARD.search(text):
            files.append(path)
    return files


def file_kind(path):
    text = path.read_text()
    if CRATE_GUARD.search(text) and SKIP_MACRO in text:
        return "crate+skip"
    if CRATE_GUARD.search(text):
        return "crate"
    if SKIP_MACRO in text:
        return "skip"
    return "plain"


def parse_tests(source, target):
    modules = []
    for match in re.finditer(r"(?m)^\s*(?:pub\s+)?mod\s+(\w+)\s*\{", source):
        brace = source.find("{", match.end() - 1)
        body = guarded.fn_body(source, brace)
        modules.append((match.start(), match.start() + len(body), match.group(1)))
    tests = []
    for match in guarded.TEST_FN.finditer(source):
        attrs = match.group("attrs")
        if "#[test]" not in attrs:
            continue
        brace = source.find("{", match.end())
        if brace < 0:
            continue
        body = guarded.fn_body(source, brace)
        ignored = "#[ignore" in attrs
        guarded_test = bool(
            guarded.GUARD_RETURN.search(body)
            or guarded.GUARD_ENSURE.search(body)
            or guarded.GUARD_MACRO.search(body)
        )
        mac_attr = (
            '#[cfg(not(target_os = "macos"))]' not in attrs
            and '#[cfg(target_os = "linux")]' not in attrs
        )
        path = [
            name for start, end, name in sorted(modules) if start < match.start() < end
        ]
        name = "::".join(path + [match.group("name")])
        tests.append(
            {
                "target": target,
                "name": name,
                "ignored": ignored,
                "guarded": guarded_test,
                "mac_applicable": mac_attr and not ignored,
            }
        )
    return tests


def discover(root):
    files = other_test_files(root)
    targets = [path.stem for path in files]
    tests = []
    for path in files:
        kind = file_kind(path)
        for test in parse_tests(path.read_text(), path.stem):
            test["kind"] = kind
            tests.append(test)
    return files, targets, tests


def expected_tests(tests, skip):
    return guarded.expected_tests(tests, skip)


def parse_shard(value):
    match = re.fullmatch(r"(\d+)/(\d+)", value)
    if not match:
        raise argparse.ArgumentTypeError(f"shard must be INDEX/TOTAL, got {value!r}")
    shard, shards = (int(part) for part in match.groups())
    if shards < 1 or shard < 1 or shard > shards:
        raise argparse.ArgumentTypeError(f"shard out of range: {value!r}")
    return shard, shards


def shard_targets(targets, expected, shard, shards):
    if shards < 1 or shard < 1 or shard > shards:
        raise ValueError(f"shard {shard}/{shards} is out of range")
    bins = [[] for _ in range(shards)]
    loads = [0] * shards
    ranked = sorted(targets, key=lambda name: (-(len(expected.get(name, [])) + 1), name))
    for target in ranked:
        slot = min(range(shards), key=lambda index: (loads[index], index))
        bins[slot].append(target)
        loads[slot] += len(expected.get(target, [])) + 1
    return sorted(bins[shard - 1])


def skip_notice_errors(target, output):
    names = list(dict.fromkeys(SKIP_NOTICE.findall(output)))
    return [f"{target}: {name} returned early with skip_unless_macos" for name in names]


def last_passed_count(output):
    matches = re.findall(
        r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;",
        output,
        re.M,
    )
    return tuple(int(part) for part in matches[-1]) if matches else None


def verify_target(target, output, expected, skipped):
    statuses = guarded.parse_results(output)
    errors, wanted = guarded.status_errors(target, statuses, expected, skipped)
    counts = last_passed_count(output)
    if counts is None:
        errors.append(f"{target}: no cargo test result summary")
    else:
        passed, failed, ignored = counts
        if passed != len(wanted):
            errors.append(f"{target}: expected {len(wanted)} passed, got {passed}")
        if failed:
            errors.append(f"{target}: {failed} failed")
    errors.extend(skip_notice_errors(target, output))
    return errors


def exclusion_records(skip):
    records = []
    for key in skip:
        issue, reason = EXCLUDED_OTHER_TESTS.get(key, ("", ""))
        records.append((key, issue, reason))
    return records


def build_targets(root, targets, timeout):
    command = ["cargo", "test", "--locked", "-p", "app", "--no-run"]
    for target in targets:
        command.extend(["--test", target])
    print(f"== build {len(targets)} targets", flush=True)
    with subprocess.Popen(
        command,
        cwd=root,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    ) as process:
        try:
            output, _ = process.communicate(timeout=timeout)
            timed_out = False
        except subprocess.TimeoutExpired:
            timed_out = True
            try:
                os.killpg(os.getpgid(process.pid), signal.SIGKILL)
            except ProcessLookupError:
                pass
            output, _ = process.communicate()
        returncode = process.returncode if process.returncode is not None else -1
    print(output or "", end="", flush=True)
    return returncode, output or "", timed_out


def rerun_missing(root, target, names, timeout, log_dir):
    statuses = {}
    for name in names:
        rerun_code, rerun_output, rerun_timeout = guarded.run_single_test(
            root, target, name, min(timeout, 60), log_dir
        )
        if rerun_timeout:
            statuses[name] = "timed out"
            continue
        rerun_status = guarded.parse_results(rerun_output).get(name)
        notices = SKIP_NOTICE.findall(rerun_output)
        if rerun_status == "ok" and notices:
            statuses[name] = "returned early with skip_unless_macos"
        elif rerun_status == "ok" and last_passed_count(rerun_output) is None:
            statuses[name] = "no cargo test result summary"
        elif rerun_status is not None:
            statuses[name] = rerun_status
        else:
            statuses[name] = f"cargo test exited {rerun_code}"
    return statuses


def run_suite(
    root,
    skip=None,
    timeout=240,
    log_dir=None,
    shard=1,
    shards=1,
    require_macos=True,
    build_timeout=1200,
):
    skip = list(EXCLUDED_OTHER_TESTS) if skip is None else skip
    if require_macos and sys.platform != "darwin":
        print("::error::macOS-only app tests must run on macOS")
        print("failed: 1 problems")
        return 1
    files, targets, tests = discover(root)
    expected, skipped = expected_tests(tests, skip)
    selected = shard_targets(targets, expected, shard, shards)
    skip_files = sum(1 for path in files if file_kind(path) == "skip")
    crate_files = sum(1 for path in files if file_kind(path) == "crate")
    ignored = sum(1 for test in tests if test["ignored"])
    selected_expected = sum(len(expected.get(target, [])) for target in selected)
    selected_skipped = sum(1 for key in skipped if key.partition("::")[0] in set(selected))
    print(f"macOS-only app test files: {len(files)} ({skip_files} skip_unless_macos, {crate_files} crate-level)")
    print(f"app test targets without a cfg! guard: {len(targets)}")
    print(f"tests: {len(tests)} total, {sum(len(v) for v in expected.values())} expected, {ignored} ignored, {len(skipped)} excluded")
    print(f"shard {shard}/{shards}: {len(selected)} targets, {selected_expected - selected_skipped} tests expected to run")
    for key, issue, reason in exclusion_records(skip):
        issue_text = f" ({issue}: {reason})" if issue else ""
        print(f"EXCLUDED-OTHER {key}{issue_text}")
    if not files or not expected:
        print("::error::no other macOS-only app tests found")
        return 1
    errors = []
    runnable = [target for target in selected if expected.get(target)]
    for target in selected:
        if not expected.get(target):
            print(f"skip {target}: no non-ignored macOS tests", flush=True)
    started = time.monotonic()
    build_failed = False
    with guarded.DiskMonitor(root) as disk:
        if runnable:
            build_code, _, build_timed_out = build_targets(root, runnable, build_timeout)
            if build_timed_out:
                errors.append(f"build timed out after {build_timeout}s")
                build_failed = True
            elif build_code != 0:
                errors.append(f"build exited {build_code}")
                build_failed = True
        if not build_failed:
            for target in runnable:
                returncode, output, timed_out = guarded.run_target(root, target, skip, "", timeout, log_dir)
                wants = expected.get(target, [])
                skipped_names = {
                    key.partition("::")[2] for key in skipped if key.startswith(target + "::")
                }
                if timed_out:
                    errors.append(f"{target}: timed out after {timeout}s")
                    statuses = guarded.parse_results(output)
                    running = set(re.findall(r"^test (\S+) \.\.\.\s*$", output, re.M))
                    missing = [
                        name for name in wants if name not in statuses and name not in skipped_names
                    ]
                    if statuses or running:
                        for name in missing:
                            if name in running:
                                statuses[name] = "timed out"
                        rest = [name for name in missing if name not in running]
                        statuses.update(rerun_missing(root, target, rest, timeout, log_dir))
                        rerun_errors, _ = guarded.status_errors(target, statuses, wants, skipped)
                        errors.extend(rerun_errors)
                        guarded.cleanup_target(root, target)
                        continue
                elif returncode != 0:
                    statuses = guarded.parse_results(output)
                    missing = [
                        name for name in wants if name not in statuses and name not in skipped_names
                    ]
                    if missing and statuses:
                        statuses.update(rerun_missing(root, target, missing, timeout, log_dir))
                        rerun_errors, _ = guarded.status_errors(target, statuses, wants, skipped)
                        errors.extend(rerun_errors)
                        if not rerun_errors:
                            errors.append(f"{target}: cargo test exited {returncode}")
                        guarded.cleanup_target(root, target)
                        continue
                    errors.append(f"{target}: cargo test exited {returncode}")
                errors.extend(verify_target(target, output, wants, skipped))
                guarded.cleanup_target(root, target)
    elapsed = time.monotonic() - started
    gib = 1024 ** 3
    baseline_used = disk.baseline_used / gib
    peak_used = disk.peak_used / gib
    peak_delta = (disk.peak_used - disk.baseline_used) / gib
    min_free = disk.min_free / gib
    failed_targets = {error.split(":", 1)[0].split("::", 1)[0] for error in errors}
    passed = 0 if build_failed else len(runnable) - len(failed_targets)
    print(f"macOS-only other suites: {passed}/{len(runnable)} targets without errors")
    print(f"timing: {elapsed:.1f}s elapsed")
    print(
        f"disk: baseline_used={baseline_used:.2f} GiB peak_used={peak_used:.2f} GiB "
        f"peak_delta={peak_delta:.2f} GiB min_free={min_free:.2f} GiB"
    )
    print(
        f"RESULTS elapsed_seconds={elapsed:.1f} peak_disk_used_gib={peak_used:.2f} "
        f"peak_disk_delta_gib={peak_delta:.2f} min_free_gib={min_free:.2f}"
    )
    if errors:
        for error in errors:
            print(f"::error::{error}")
        print(f"failed: {len(errors)} problems")
        return 1
    ran = selected_expected - selected_skipped
    print(f"all {len(runnable)} targets passed; {ran} listed tests ran")
    return 0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default=str(ROOT))
    parser.add_argument("--timeout", type=int, default=240)
    parser.add_argument("--log-dir", default="")
    parser.add_argument("--shard", type=parse_shard, default=(1, 1))
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    root = Path(args.root).resolve()
    if args.list:
        files, targets, tests = discover(root)
        expected, skipped = expected_tests(tests, list(EXCLUDED_OTHER_TESTS))
        kinds = {}
        for path in files:
            kind = file_kind(path)
            kinds[kind] = kinds.get(kind, 0) + 1
        print(f"files: {len(files)} {kinds}")
        print(f"tests: {len(tests)} total, {sum(len(v) for v in expected.values())} expected, {len(skipped)} excluded")
        for key, issue, reason in exclusion_records(list(EXCLUDED_OTHER_TESTS)):
            print(f"EXCLUDED-OTHER {key} ({issue}: {reason})")
        for target in targets:
            names = [test["name"] for test in tests if test["target"] == target and test["mac_applicable"]]
            print(f"{target}: {len(names)}")
        return 0
    log_dir = Path(args.log_dir) if args.log_dir else None
    if log_dir:
        log_dir.mkdir(parents=True, exist_ok=True)
    shard, shards = args.shard
    return run_suite(root, None, args.timeout, log_dir, shard, shards)


if __name__ == "__main__":
    sys.exit(main())
