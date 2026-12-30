mod common;

#[test]
fn proxy() {
    s023b::maybe_run_queue_proxy();
    common::proxy_child();
}

#[path = "account_availability.rs"]
mod account_availability;
#[path = "account_logout.rs"]
mod account_logout;
#[path = "account_switch.rs"]
mod account_switch;
#[path = "ads_controls.rs"]
mod ads_controls;
#[path = "agreements.rs"]
mod agreements;
#[path = "approval_queue.rs"]
mod approval_queue;
#[path = "archived_chats.rs"]
mod archived_chats;
#[path = "artifact_annotations.rs"]
mod artifact_annotations;
#[path = "artifact_tab.rs"]
mod artifact_tab;
#[path = "automation_run_now.rs"]
mod automation_run_now;
#[path = "automation_share.rs"]
mod automation_share;
#[path = "automation_worktree.rs"]
mod automation_worktree;
#[path = "browser_annotations.rs"]
mod browser_annotations;
#[path = "browser_panel.rs"]
mod browser_panel;
#[path = "browsing_history.rs"]
mod browsing_history;
#[path = "chat_mentions.rs"]
mod chat_mentions;
#[path = "chat_notifications.rs"]
mod chat_notifications;
#[path = "chat_shell.rs"]
mod chat_shell;
#[path = "chatgpt_chat.rs"]
mod chatgpt_chat;
#[path = "chatgpt_conversation.rs"]
mod chatgpt_conversation;
#[path = "chatgpt_health_profile.rs"]
mod chatgpt_health_profile;
#[path = "chatgpt_modes.rs"]
mod chatgpt_modes;
#[path = "cloud_computer.rs"]
mod cloud_computer;
#[path = "cloud_task_native.rs"]
mod cloud_task_native;
#[path = "cloud_terminal.rs"]
mod cloud_terminal;
#[path = "code_review_settings.rs"]
mod code_review_settings;
#[path = "command_destinations.rs"]
mod command_destinations;
#[path = "command_dispatch.rs"]
mod command_dispatch;
#[path = "comment_capture.rs"]
mod comment_capture;
#[path = "composer_controls.rs"]
mod composer_controls;
#[path = "computer_history.rs"]
mod computer_history;
#[path = "computer_use_approvals.rs"]
mod computer_use_approvals;
#[path = "computer_use_lifecycle.rs"]
mod computer_use_lifecycle;
#[path = "computer_use_native.rs"]
mod computer_use_native;
#[path = "computer_use_settings.rs"]
mod computer_use_settings;
#[path = "context_files.rs"]
mod context_files;
#[path = "conversation_fixtures.rs"]
mod conversation_fixtures;
#[path = "deep_link.rs"]
mod deep_link;
#[path = "dictation.rs"]
mod dictation;
#[path = "diff_comments.rs"]
mod diff_comments;
#[path = "diff_content.rs"]
mod diff_content;
#[path = "diff_context.rs"]
mod diff_context;
#[path = "diff_controls.rs"]
mod diff_controls;
#[path = "diff_file_reads.rs"]
mod diff_file_reads;
#[path = "diff_preview.rs"]
mod diff_preview;
#[path = "diff_repositories.rs"]
mod diff_repositories;
#[path = "diff_review.rs"]
mod diff_review;
#[path = "diff_states.rs"]
mod diff_states;
#[path = "diff_viewed.rs"]
mod diff_viewed;
#[path = "dots.rs"]
mod dots;
#[path = "error_shell.rs"]
mod error_shell;
#[path = "explore_mcp_side_tab.rs"]
mod explore_mcp_side_tab;
#[path = "f0a.rs"]
mod f0a;
#[path = "f1a.rs"]
mod f1a;
#[path = "f1b.rs"]
mod f1b;
#[path = "f1c.rs"]
mod f1c;
#[path = "f1d.rs"]
mod f1d;
#[path = "f1d_projects.rs"]
mod f1d_projects;
#[path = "f2a.rs"]
mod f2a;
#[path = "f2b.rs"]
mod f2b;
#[path = "f2c.rs"]
mod f2c;
#[path = "f3a.rs"]
mod f3a;
#[path = "f3b.rs"]
mod f3b;
#[path = "f3c.rs"]
mod f3c;
#[path = "feedback.rs"]
mod feedback;
#[path = "file_editor.rs"]
mod file_editor;
#[path = "file_preview.rs"]
mod file_preview;
#[path = "files_panel.rs"]
mod files_panel;
#[path = "first_app_connected.rs"]
mod first_app_connected;
#[path = "fullscreen.rs"]
mod fullscreen;
#[path = "generated_image.rs"]
mod generated_image;
#[path = "git_commit.rs"]
mod git_commit;
#[path = "git_revert.rs"]
mod git_revert;
#[path = "git_revert_ui.rs"]
mod git_revert_ui;
#[path = "git_review.rs"]
mod git_review;
#[path = "git_settings.rs"]
mod git_settings;
#[path = "git_stage.rs"]
mod git_stage;
#[path = "goals.rs"]
mod goals;
#[path = "gpts_fixtures.rs"]
mod gpts_fixtures;
#[path = "home_features.rs"]
mod home_features;
#[path = "home_menus.rs"]
mod home_menus;
#[path = "hook_stats.rs"]
mod hook_stats;
#[path = "host.rs"]
mod host;
#[path = "host_images.rs"]
mod host_images;
#[path = "image_models.rs"]
mod image_models;
#[path = "images_library_fixture.rs"]
mod images_library_fixture;
#[path = "keyboard_shortcuts.rs"]
mod keyboard_shortcuts;
#[path = "live_rig.rs"]
mod live_rig;
#[path = "live_thread_settings.rs"]
mod live_thread_settings;
#[path = "mcp_skills.rs"]
mod mcp_skills;
#[path = "mini_pets.rs"]
mod mini_pets;
#[path = "mobile_pairing.rs"]
mod mobile_pairing;
#[path = "ms1.rs"]
mod ms1;
#[path = "ms2.rs"]
mod ms2;
#[path = "ms6a.rs"]
mod ms6a;
#[path = "native_menus.rs"]
mod native_menus;
#[path = "navigation_state.rs"]
mod navigation_state;
#[path = "new_tab.rs"]
mod new_tab;
#[path = "oauth.rs"]
mod oauth;
#[path = "onboarding.rs"]
mod onboarding;
#[path = "orbit_tasks_fixture.rs"]
mod orbit_tasks_fixture;
#[path = "parental_controls.rs"]
mod parental_controls;
#[path = "passwords.rs"]
mod passwords;
#[path = "permission_requirements.rs"]
mod permission_requirements;
#[path = "permissions.rs"]
mod permissions;
#[path = "plan_mode.rs"]
mod plan_mode;
#[path = "plan_panel.rs"]
mod plan_panel;
#[path = "plugin_mentions.rs"]
mod plugin_mentions;
#[path = "plugins.rs"]
mod plugins;
#[path = "plugins_capture.rs"]
mod plugins_capture;
#[path = "plugins_rail.rs"]
mod plugins_rail;
#[path = "priority_activity.rs"]
mod priority_activity;
#[path = "profile_page.rs"]
mod profile_page;
#[path = "project_picker.rs"]
mod project_picker;
#[path = "projects_page.rs"]
mod projects_page;
#[path = "prompt_history.rs"]
mod prompt_history;
#[path = "proof_matrix.rs"]
mod proof_matrix;
#[path = "pull_request_tab.rs"]
mod pull_request_tab;
#[path = "pull_requests.rs"]
mod pull_requests;
#[path = "qa.rs"]
mod qa;
#[path = "queue_options.rs"]
mod queue_options;
#[path = "queue_paused.rs"]
mod queue_paused;
#[path = "quit_guard.rs"]
mod quit_guard;
#[path = "rail_gpts.rs"]
mod rail_gpts;
#[path = "rail_images.rs"]
mod rail_images;
#[path = "rail_maps.rs"]
mod rail_maps;
#[path = "rail_sites.rs"]
mod rail_sites;
#[path = "rail_space.rs"]
mod rail_space;
#[path = "read_thread_terminal.rs"]
mod read_thread_terminal;
#[path = "remote_project.rs"]
mod remote_project;
#[path = "replay.rs"]
mod replay;
#[path = "review_start.rs"]
mod review_start;
#[path = "s001.rs"]
mod s001;
#[path = "s001b.rs"]
mod s001b;
#[path = "s002.rs"]
mod s002;
#[path = "s003.rs"]
mod s003;
#[path = "s003_sections.rs"]
mod s003_sections;
#[path = "s004.rs"]
mod s004;
#[path = "s005.rs"]
mod s005;
#[path = "s006.rs"]
mod s006;
#[path = "s007.rs"]
mod s007;
#[path = "s008.rs"]
mod s008;
#[path = "s009.rs"]
mod s009;
#[path = "s010.rs"]
mod s010;
#[path = "s011.rs"]
mod s011;
#[path = "s012.rs"]
mod s012;
#[path = "s013.rs"]
mod s013;
#[path = "s014.rs"]
mod s014;
#[path = "s015.rs"]
mod s015;
#[path = "s016.rs"]
mod s016;
#[path = "s017.rs"]
mod s017;
#[path = "s017b.rs"]
mod s017b;
#[path = "s018.rs"]
mod s018;
#[path = "s019.rs"]
mod s019;
#[path = "s020.rs"]
mod s020;
#[path = "s021.rs"]
mod s021;
#[path = "s022.rs"]
mod s022;
#[path = "s023.rs"]
mod s023;
#[path = "s023b.rs"]
mod s023b;
#[path = "s024.rs"]
mod s024;
#[path = "s025.rs"]
mod s025;
#[path = "s025_rank.rs"]
mod s025_rank;
#[path = "s026.rs"]
mod s026;
#[path = "s027.rs"]
mod s027;
#[path = "s028.rs"]
mod s028;
#[path = "s029.rs"]
mod s029;
#[path = "s030.rs"]
mod s030;
#[path = "s031.rs"]
mod s031;
#[path = "s032.rs"]
mod s032;
#[path = "s033.rs"]
mod s033;
#[path = "s034.rs"]
mod s034;
#[path = "s034b.rs"]
mod s034b;
#[path = "s035.rs"]
mod s035;
#[path = "s035b.rs"]
mod s035b;
#[path = "s036.rs"]
mod s036;
#[path = "s037.rs"]
mod s037;
#[path = "scheduled_history.rs"]
mod scheduled_history;
#[path = "scheduled_list.rs"]
mod scheduled_list;
#[path = "section_actions.rs"]
mod section_actions;
#[path = "security_cloud.rs"]
mod security_cloud;
#[path = "security_settings.rs"]
mod security_settings;
#[path = "server_requests.rs"]
mod server_requests;
#[path = "settings_actions.rs"]
mod settings_actions;
#[path = "settings_git_family.rs"]
mod settings_git_family;
#[path = "settings_import.rs"]
mod settings_import;
#[path = "shortcut_actions.rs"]
mod shortcut_actions;
#[path = "shortcut_chat_actions.rs"]
mod shortcut_chat_actions;
#[path = "shortcut_chat_modes.rs"]
mod shortcut_chat_modes;
#[path = "shortcut_navigation.rs"]
mod shortcut_navigation;
#[path = "shortcuts_dialog.rs"]
mod shortcuts_dialog;
#[path = "sidebar_groups.rs"]
mod sidebar_groups;
#[path = "sidebar_search.rs"]
mod sidebar_search;
#[path = "sidebar_search_host.rs"]
mod sidebar_search_host;
#[path = "sketch.rs"]
mod sketch;
#[path = "slash_commands.rs"]
mod slash_commands;
#[path = "sources_panel.rs"]
mod sources_panel;
#[path = "space_debug_selectors.rs"]
mod space_debug_selectors;
#[path = "space_library.rs"]
mod space_library;
#[path = "space_library_share.rs"]
mod space_library_share;
#[path = "space_page_tab.rs"]
mod space_page_tab;
#[path = "space_sites.rs"]
mod space_sites;
#[path = "start_failure.rs"]
mod start_failure;
#[path = "storage_capture.rs"]
mod storage_capture;
#[path = "stream_fade.rs"]
mod stream_fade;
#[path = "subagents_panel.rs"]
mod subagents_panel;
#[path = "tab_menu.rs"]
mod tab_menu;
#[path = "task_create.rs"]
mod task_create;
#[path = "task_delete.rs"]
mod task_delete;
#[path = "terminal_live_capture.rs"]
mod terminal_live_capture;
#[path = "terminal_states.rs"]
mod terminal_states;
#[path = "thread_drafts.rs"]
mod thread_drafts;
#[path = "thread_git_actions.rs"]
mod thread_git_actions;
#[path = "thread_hosts.rs"]
mod thread_hosts;
#[path = "thread_items.rs"]
mod thread_items;
#[path = "thread_recovery.rs"]
mod thread_recovery;
#[path = "thread_row_menu.rs"]
mod thread_row_menu;
#[path = "trusted_contact.rs"]
mod trusted_contact;
#[path = "updater.rs"]
mod updater;
#[path = "voice_settings.rs"]
mod voice_settings;
#[path = "window_ui_scale.rs"]
mod window_ui_scale;
#[path = "work_home_rail.rs"]
mod work_home_rail;
#[path = "workspace_layout.rs"]
mod workspace_layout;
