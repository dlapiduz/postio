//! One custom-harness binary for the crate's GTK cases (ADR 0043): GTK may be initialised from one
//! thread per process (#41), and linking GTK per binary was the dominant cost (#329).
//! A new case is a module here and a row in `CASES`; `--list` output is a contract that
//! `list_contract.rs` checks.

mod body_view;
mod body_view_a11y;
mod body_view_fallback;
mod body_view_find;
mod body_view_highlight;
mod body_view_resets;
mod body_view_select;
mod body_view_theme;
mod body_view_zoom;
mod capture;
mod checkrow;
mod components;
mod composer_attachments;
mod composer_autosave;
mod composer_confirms;
mod composer_document;
mod composer_focus;
mod composer_formatting;
mod composer_host;
mod composer_inline_image;
mod composer_markdown;
mod composer_markdown_source;
mod composer_native_a11y;
mod composer_native_basic;
mod composer_native_blocks;
mod composer_native_caret;
mod composer_native_clipboard;
mod composer_native_conformance;
mod composer_native_counts;
mod composer_native_css;
mod composer_native_format;
mod composer_native_history;
mod composer_native_image;
mod composer_native_ime;
mod composer_native_input;
mod composer_native_patch;
mod composer_native_quote;
mod composer_native_render;
mod composer_native_table;
mod composer_pickers;
mod composer_recipient_select;
mod composer_recipients;
mod composer_remote_image;
mod composer_resume;
mod composer_schedule_send;
mod composer_signature_default;
mod composer_size;
mod composer_toolbar;
mod composer_tracking_notice;
mod display_required;
mod drag_out;
mod first_frame;
mod harness;
mod jank;
mod list_contract;
mod list_model;
mod list_model_generic;
mod list_recycling;
mod onboarding;
mod onboarding_enter;
mod onboarding_sync_window;
mod one_allowlist;
mod picker_frame;
mod pickers;
mod present_compose;
mod present_config;
mod present_onboarding;
mod present_reading;
mod quote_folds;
mod reader_anchor;
mod reader_corpus;
mod reader_fallback;
mod reader_fonts;
mod reader_notices;
mod reader_scroll;
mod reader_teardown;
mod reader_treatment;
mod reader_under_header;
mod recipient_chips;
mod segmented;
mod settings_account_detail;
mod settings_accounts;
mod settings_agents;
mod settings_filters;
mod settings_frame;
mod settings_keys;
mod settings_model;
mod settings_privacy;
mod settings_sync;
mod settings_unsubscribe;
mod settings_words;
mod small_widgets;
mod source_headers;
mod spike_preedit;
mod storyboard_chain_delivery;
mod storyboard_outline;
mod storyboard_reach;
mod storyboard_settle;
mod storyboard_support;
mod storyboard_typing;
mod support;
mod support_compose;
mod support_reader;
mod toast;
mod toast_tone_and_undo;
mod widgets_css;

/// A name here still runs when asked for explicitly and still appears in `--list`. `#[ignore]`
/// means only that this machine may lack what the case needs.
const IGNORED: &[&str] = &[];

const CASES: &[(&str, fn())] = &[
    (
        "composer_native_input::a_replys_blank_line_takes_a_list_that_leaves_on_an_empty_item",
        composer_native_input::a_replys_blank_line_takes_a_list_that_leaves_on_an_empty_item
            as fn(),
    ),
    (
        "composer_native_counts::a_keystroke_in_five_thousand_words_touches_one_block",
        composer_native_counts::a_keystroke_in_five_thousand_words_touches_one_block as fn(),
    ),
    (
        "composer_native_counts::a_long_draft_opens_with_no_web_process",
        composer_native_counts::a_long_draft_opens_with_no_web_process as fn(),
    ),
    (
        "composer_native_css::a_scheme_change_restyles_and_keeps_the_caret_and_the_history",
        composer_native_css::a_scheme_change_restyles_and_keeps_the_caret_and_the_history as fn(),
    ),
    (
        "composer_native_a11y::the_body_is_a_named_text_box_with_gtks_accessible_text",
        composer_native_a11y::the_body_is_a_named_text_box_with_gtks_accessible_text as fn(),
    ),
    (
        "composer_native_a11y::every_formatting_command_on_the_toolbar_has_a_name",
        composer_native_a11y::every_formatting_command_on_the_toolbar_has_a_name as fn(),
    ),
    (
        "composer_native_history::a_typing_run_is_one_step_and_undo_puts_the_caret_back",
        composer_native_history::a_typing_run_is_one_step_and_undo_puts_the_caret_back as fn(),
    ),
    (
        "composer_native_history::past_the_runs_window_every_keystroke_is_a_step",
        composer_native_history::past_the_runs_window_every_keystroke_is_a_step as fn(),
    ),
    (
        "composer_native_history::a_conversion_is_its_own_step_after_the_run_that_typed_it",
        composer_native_history::a_conversion_is_its_own_step_after_the_run_that_typed_it as fn(),
    ),
    (
        "composer_native_format::the_toolbar_lights_what_the_caret_is_in",
        composer_native_format::the_toolbar_lights_what_the_caret_is_in as fn(),
    ),
    (
        "composer_native_quote::the_quote_is_read_only_and_typing_into_it_changes_nothing",
        composer_native_quote::the_quote_is_read_only_and_typing_into_it_changes_nothing as fn(),
    ),
    (
        "composer_native_quote::backspace_after_the_quote_removes_it_whole_and_undo_gives_it_back",
        composer_native_quote::backspace_after_the_quote_removes_it_whole_and_undo_gives_it_back as fn(),
    ),
    (
        "composer_native_quote::the_quote_opens_folded_to_its_first_lines",
        composer_native_quote::the_quote_opens_folded_to_its_first_lines as fn(),
    ),
    (
        "composer_native_quote::a_folded_quote_says_how_many_lines_it_holds_back_and_its_notice_opens_it",
        composer_native_quote::a_folded_quote_says_how_many_lines_it_holds_back_and_its_notice_opens_it as fn(),
    ),
    (
        "composer_native_quote::the_notice_never_covers_the_text_below_the_quote",
        composer_native_quote::the_notice_never_covers_the_text_below_the_quote as fn(),
    ),
    (
        "composer_native_quote::the_count_leaves_out_the_blank_lines_between_paragraphs",
        composer_native_quote::the_count_leaves_out_the_blank_lines_between_paragraphs as fn(),
    ),
    (
        "composer_native_image::an_inline_image_is_a_picture_of_its_blob_at_its_place",
        composer_native_image::an_inline_image_is_a_picture_of_its_blob_at_its_place as fn(),
    ),
    (
        "composer_native_image::an_inserted_image_is_anchored_and_one_backspace_takes_it_whole",
        composer_native_image::an_inserted_image_is_anchored_and_one_backspace_takes_it_whole as fn(),
    ),
    (
        "composer_pickers::table_inside_a_table_opens_its_picker_where_3_then_c_adds_and_centres_a_column",
        composer_pickers::table_inside_a_table_opens_its_picker_where_3_then_c_adds_and_centres_a_column as fn(),
    ),
    (
        "composer_pickers::the_formatting_picker_names_the_paragraph_and_its_digits_choose_the_level",
        composer_pickers::the_formatting_picker_names_the_paragraph_and_its_digits_choose_the_level as fn(),
    ),
    (
        "composer_pickers::the_formatting_picker_filters_says_when_nothing_matches_and_runs_a_chord",
        composer_pickers::the_formatting_picker_filters_says_when_nothing_matches_and_runs_a_chord as fn(),
    ),
    (
        "composer_pickers::the_toolbar_ends_with_formatting_and_teaches_the_new_marks",
        composer_pickers::the_toolbar_ends_with_formatting_and_teaches_the_new_marks as fn(),
    ),
    (
        "composer_pickers::the_formatting_picker_opens_on_the_checked_block_so_return_runs_what_is_seen",
        composer_pickers::the_formatting_picker_opens_on_the_checked_block_so_return_runs_what_is_seen as fn(),
    ),
    (
        "composer_pickers::the_code_language_picker_names_the_block_and_keeps_the_last_four",
        composer_pickers::the_code_language_picker_names_the_block_and_keeps_the_last_four as fn(),
    ),
    (
        "composer_native_clipboard::hostile_html_pastes_narrowed",
        composer_native_clipboard::hostile_html_pastes_narrowed as fn(),
    ),
    (
        "composer_native_clipboard::plain_text_pastes_a_paragraph_per_line",
        composer_native_clipboard::plain_text_pastes_a_paragraph_per_line as fn(),
    ),
    (
        "composer_native_clipboard::paste_as_markdown_brings_its_constructs_and_plain_paste_its_text",
        composer_native_clipboard::paste_as_markdown_brings_its_constructs_and_plain_paste_its_text as fn(),
    ),
    (
        "composer_native_clipboard::cut_then_paste_gives_the_marks_back",
        composer_native_clipboard::cut_then_paste_gives_the_marks_back as fn(),
    ),
    (
        "composer_native_clipboard::a_copy_carries_no_drawn_bullet",
        composer_native_clipboard::a_copy_carries_no_drawn_bullet as fn(),
    ),
    (
        "composer_native_caret::a_caret_on_a_bullet_lands_on_the_items_text",
        composer_native_caret::a_caret_on_a_bullet_lands_on_the_items_text as fn(),
    ),
    (
        "composer_native_caret::home_skips_the_bullet_and_end_stays_on_the_text",
        composer_native_caret::home_skips_the_bullet_and_end_stays_on_the_text as fn(),
    ),
    (
        "composer_native_caret::a_click_in_the_reply_quote_lands_after_it",
        composer_native_caret::a_click_in_the_reply_quote_lands_after_it as fn(),
    ),
    (
        "composer_native_caret::a_selection_keeps_its_place_across_a_patch_of_another_block",
        composer_native_caret::a_selection_keeps_its_place_across_a_patch_of_another_block as fn(),
    ),
    (
        "composer_native_caret::the_caret_crosses_the_views_as_a_place_in_the_document",
        composer_native_caret::the_caret_crosses_the_views_as_a_place_in_the_document as fn(),
    ),
    (
        "composer_native_caret::a_loaded_body_takes_typing_at_its_start",
        composer_native_caret::a_loaded_body_takes_typing_at_its_start as fn(),
    ),
    (
        "composer_native_ime::a_cjk_composition_in_a_list_item_is_one_commit_and_one_undo",
        composer_native_ime::a_cjk_composition_in_a_list_item_is_one_commit_and_one_undo as fn(),
    ),
    (
        "composer_native_ime::escape_cancels_a_composition_and_the_document_is_untouched",
        composer_native_ime::escape_cancels_a_composition_and_the_document_is_untouched as fn(),
    ),
    (
        "composer_native_input::typed_text_goes_through_the_engine_not_the_buffer",
        composer_native_input::typed_text_goes_through_the_engine_not_the_buffer as fn(),
    ),
    (
        "composer_native_input::enter_and_shift_enter_split_and_break",
        composer_native_input::enter_and_shift_enter_split_and_break as fn(),
    ),
    (
        "composer_native_input::backspace_and_delete_take_characters_words_and_join_blocks",
        composer_native_input::backspace_and_delete_take_characters_words_and_join_blocks as fn(),
    ),
    (
        "composer_native_input::tab_nests_a_list_item_and_elsewhere_moves_on",
        composer_native_input::tab_nests_a_list_item_and_elsewhere_moves_on as fn(),
    ),
    (
        "composer_native_input::a_typed_sequence_converts_in_place",
        composer_native_input::a_typed_sequence_converts_in_place as fn(),
    ),
    (
        "composer_native_input::a_composer_command_reaches_its_intent",
        composer_native_input::a_composer_command_reaches_its_intent as fn(),
    ),
    (
        "composer_native_table::the_typed_rows_become_a_table_that_tab_walks",
        composer_native_table::the_typed_rows_become_a_table_that_tab_walks as fn(),
    ),
    (
        "composer_native_table::the_columns_line_up_and_qty_is_right_aligned",
        composer_native_table::the_columns_line_up_and_qty_is_right_aligned as fn(),
    ),
    (
        "composer_native_table::the_header_is_bold_and_a_grid_is_drawn_around_the_cells",
        composer_native_table::the_header_is_bold_and_a_grid_is_drawn_around_the_cells as fn(),
    ),
    (
        "composer_native_patch::a_keystroke_is_a_patch_of_its_block_and_nothing_else_writes",
        composer_native_patch::a_keystroke_is_a_patch_of_its_block_and_nothing_else_writes as fn(),
    ),
    (
        "picker_frame::a_picker_can_name_its_own_digits_and_check_its_rows",
        picker_frame::a_picker_can_name_its_own_digits_and_check_its_rows as fn(),
    ),
    (
        "picker_frame::a_key_the_frame_does_not_answer_goes_to_its_owner",
        picker_frame::a_key_the_frame_does_not_answer_goes_to_its_owner as fn(),
    ),
    (
        "picker_frame::a_picker_opens_above_its_point_when_there_is_no_room_below",
        picker_frame::a_picker_opens_above_its_point_when_there_is_no_room_below as fn(),
    ),
    (
        "picker_frame::the_frame_takes_0_and_5_to_9_and_chooses_with_1_to_4_only",
        picker_frame::the_frame_takes_0_and_5_to_9_and_chooses_with_1_to_4_only as fn(),
    ),
    (
        "composer_native_blocks::four_hashes_and_a_space_make_a_level_4_heading",
        composer_native_blocks::four_hashes_and_a_space_make_a_level_4_heading as fn(),
    ),
    (
        "composer_native_blocks::equals_under_a_line_make_it_a_level_1_heading",
        composer_native_blocks::equals_under_a_line_make_it_a_level_1_heading as fn(),
    ),
    (
        "composer_native_blocks::dashes_alone_are_a_divider_and_under_a_break_a_level_2_heading",
        composer_native_blocks::dashes_alone_are_a_divider_and_under_a_break_a_level_2_heading as fn(),
    ),
    (
        "composer_native_blocks::a_tasks_box_is_a_checkbox_that_marks_it_done",
        composer_native_blocks::a_tasks_box_is_a_checkbox_that_marks_it_done as fn(),
    ),
    (
        "composer_native_blocks::seven_dot_space_starts_a_list_at_7",
        composer_native_blocks::seven_dot_space_starts_a_list_at_7 as fn(),
    ),
    (
        "composer_native_blocks::a_rust_fence_opens_a_labelled_code_block_that_keeps_markers_literal",
        composer_native_blocks::a_rust_fence_opens_a_labelled_code_block_that_keeps_markers_literal as fn(),
    ),
    (
        "composer_native_blocks::every_line_of_a_code_block_sits_on_its_ground_while_typed",
        composer_native_blocks::every_line_of_a_code_block_sits_on_its_ground_while_typed as fn(),
    ),
    (
        "composer_native_blocks::a_divider_spans_the_body",
        composer_native_blocks::a_divider_spans_the_body as fn(),
    ),
    (
        "composer_native_blocks::a_quote_marker_inside_a_quote_quotes_one_level_deeper",
        composer_native_blocks::a_quote_marker_inside_a_quote_quotes_one_level_deeper as fn(),
    ),
    (
        "composer_native_blocks::enter_at_the_end_of_code_draws_the_new_line_at_once",
        composer_native_blocks::enter_at_the_end_of_code_draws_the_new_line_at_once as fn(),
    ),
    (
        "composer_formatting::typed_inline_sequences_become_their_marks",
        composer_formatting::typed_inline_sequences_become_their_marks as fn(),
    ),
    (
        "composer_formatting::a_typed_address_becomes_a_link_and_one_undo_leaves_the_words",
        composer_formatting::a_typed_address_becomes_a_link_and_one_undo_leaves_the_words as fn(),
    ),
    (
        "composer_formatting::strikethrough_and_inline_code_mark_the_selection",
        composer_formatting::strikethrough_and_inline_code_mark_the_selection as fn(),
    ),
    (
        "composer_formatting::shift_return_runs_line_break_in_both_views",
        composer_formatting::shift_return_runs_line_break_in_both_views as fn(),
    ),
    (
        "composer_formatting::the_rich_view_runs_its_block_commands",
        composer_formatting::the_rich_view_runs_its_block_commands as fn(),
    ),
    (
        "composer_formatting::normal_text_and_clear_formatting_undo_a_heading_and_a_mark",
        composer_formatting::normal_text_and_clear_formatting_undo_a_heading_and_a_mark as fn(),
    ),
    (
        "composer_formatting::a_backslash_keeps_the_marker_after_it_literal",
        composer_formatting::a_backslash_keeps_the_marker_after_it_literal as fn(),
    ),
    (
        "composer_native_render::each_block_and_mark_is_drawn_by_its_tag",
        composer_native_render::each_block_and_mark_is_drawn_by_its_tag as fn(),
    ),
    (
        "composer_native_render::struck_words_are_muted_and_inline_code_sits_on_the_code_ground",
        composer_native_render::struck_words_are_muted_and_inline_code_sits_on_the_code_ground
            as fn(),
    ),
    (
        "composer_native_render::an_empty_code_block_already_sits_on_the_code_ground",
        composer_native_render::an_empty_code_block_already_sits_on_the_code_ground as fn(),
    ),
    (
        "composer_native_render::the_reply_quote_is_one_unit_no_caret_enters",
        composer_native_render::the_reply_quote_is_one_unit_no_caret_enters as fn(),
    ),
    (
        "composer_native_render::the_persons_words_stand_apart_from_the_reply_as_the_reader_spaces_paragraphs",
        composer_native_render::the_persons_words_stand_apart_from_the_reply_as_the_reader_spaces_paragraphs
            as fn(),
    ),
    (
        "composer_native_basic::the_native_surface_holds_the_document_it_was_given",
        composer_native_basic::the_native_surface_holds_the_document_it_was_given as fn(),
    ),
    (
        "spike_preedit::a_composition_stays_out_of_the_buffer_and_its_commit_is_caught",
        spike_preedit::a_composition_stays_out_of_the_buffer_and_its_commit_is_caught as fn(),
    ),
    (
        "spike_preedit::a_patch_of_another_line_leaves_a_composition_open",
        spike_preedit::a_patch_of_another_line_leaves_a_composition_open as fn(),
    ),
    (
        "spike_preedit::escape_cancels_a_composition_and_commits_nothing",
        spike_preedit::escape_cancels_a_composition_and_commits_nothing as fn(),
    ),
    (
        "display_required::ci_has_a_display_to_run_the_gtk_suites_on",
        display_required::ci_has_a_display_to_run_the_gtk_suites_on as fn(),
    ),
    (
        "storyboard_outline::the_focused_widgets_bounds_are_drawn_over",
        storyboard_outline::the_focused_widgets_bounds_are_drawn_over as fn(),
    ),
    (
        "storyboard_outline::the_caption_carries_the_region_name",
        storyboard_outline::the_caption_carries_the_region_name as fn(),
    ),
    (
        "storyboard_outline::the_plain_frame_is_untouched",
        storyboard_outline::the_plain_frame_is_untouched as fn(),
    ),
    (
        "storyboard_outline::the_outline_sits_on_a_focused_widget_inside_a_popover",
        storyboard_outline::the_outline_sits_on_a_focused_widget_inside_a_popover as fn(),
    ),
    (
        "storyboard_settle::a_static_window_settles",
        storyboard_settle::a_static_window_settles as fn(),
    ),
    (
        "storyboard_settle::a_change_after_settling_is_a_jump_with_both_frames",
        storyboard_settle::a_change_after_settling_is_a_jump_with_both_frames as fn(),
    ),
    (
        "storyboard_settle::an_empty_window_is_blank",
        storyboard_settle::an_empty_window_is_blank as fn(),
    ),
    (
        "storyboard_settle::a_window_that_never_stops_changing_is_unsettled",
        storyboard_settle::a_window_that_never_stops_changing_is_unsettled as fn(),
    ),
    (
        "storyboard_reach::a_focused_mapped_list_is_reachable",
        storyboard_reach::a_focused_mapped_list_is_reachable as fn(),
    ),
    (
        "storyboard_reach::an_unmapped_focus_is_not_reachable",
        storyboard_reach::an_unmapped_focus_is_not_reachable as fn(),
    ),
    (
        "storyboard_reach::a_modal_dialog_over_the_window_makes_it_unreachable",
        storyboard_reach::a_modal_dialog_over_the_window_makes_it_unreachable as fn(),
    ),
    (
        "storyboard_reach::no_focus_widget_is_not_reachable",
        storyboard_reach::no_focus_widget_is_not_reachable as fn(),
    ),
    (
        "storyboard_typing::text_goes_in_at_the_cursor_of_a_focused_entry",
        storyboard_typing::text_goes_in_at_the_cursor_of_a_focused_entry as fn(),
    ),
    (
        "storyboard_typing::text_goes_in_at_the_insert_mark_of_a_focused_text_view",
        storyboard_typing::text_goes_in_at_the_insert_mark_of_a_focused_text_view as fn(),
    ),
    (
        "storyboard_typing::a_hook_takes_what_no_editable_does",
        storyboard_typing::a_hook_takes_what_no_editable_does as fn(),
    ),
    (
        "storyboard_typing::a_keyboard_on_a_list_has_nothing_to_type_into",
        storyboard_typing::a_keyboard_on_a_list_has_nothing_to_type_into as fn(),
    ),
    (
        "storyboard_chain_delivery::a_key_reaches_the_window_from_inside_a_list",
        storyboard_chain_delivery::a_key_reaches_the_window_from_inside_a_list as fn(),
    ),
    (
        "storyboard_chain_delivery::a_dialog_over_the_window_keeps_the_key_from_it",
        storyboard_chain_delivery::a_dialog_over_the_window_keeps_the_key_from_it as fn(),
    ),
    (
        "storyboard_chain_delivery::a_key_with_the_keyboard_on_nothing_is_dropped_not_delivered",
        storyboard_chain_delivery::a_key_with_the_keyboard_on_nothing_is_dropped_not_delivered as fn(),
    ),
    (
        "storyboard_chain_delivery::return_in_a_text_field_activates_it",
        storyboard_chain_delivery::return_in_a_text_field_activates_it as fn(),
    ),
    (
        "storyboard_chain_delivery::tab_moves_the_keyboard_to_the_next_control_and_shift_tab_back",
        storyboard_chain_delivery::tab_moves_the_keyboard_to_the_next_control_and_shift_tab_back as fn(),
    ),
    (
        "storyboard_chain_delivery::space_on_a_switch_flips_it",
        storyboard_chain_delivery::space_on_a_switch_flips_it as fn(),
    ),
    (
        "storyboard_chain_delivery::return_or_space_on_a_button_presses_it",
        storyboard_chain_delivery::return_or_space_on_a_button_presses_it as fn(),
    ),
    (
        "jank::a_blocked_main_loop_is_reported_with_the_action_before_it",
        jank::a_blocked_main_loop_is_reported_with_the_action_before_it as fn(),
    ),
    (
        "drag_out::nothing_is_written_until_the_drop_asks",
        drag_out::nothing_is_written_until_the_drop_asks as fn(),
    ),
    (
        "drag_out::the_sandboxed_spelling_is_offered_too",
        drag_out::the_sandboxed_spelling_is_offered_too as fn(),
    ),
    (
        "drag_out::an_export_that_produced_nothing_refuses_the_drop",
        drag_out::an_export_that_produced_nothing_refuses_the_drop as fn(),
    ),
    (
        "drag_out::a_failed_export_fails_the_drop",
        drag_out::a_failed_export_fails_the_drop as fn(),
    ),
    (
        "reader_treatment::a_reader_reports_its_treatment_and_tells_when_it_changes",
        reader_treatment::a_reader_reports_its_treatment_and_tells_when_it_changes as fn(),
    ),
    (
        "reader_treatment::a_reader_opens_a_message_in_the_treatment_the_store_remembers_for_its_sender",
        reader_treatment::a_reader_opens_a_message_in_the_treatment_the_store_remembers_for_its_sender
            as fn(),
    ),
    (
        "reader_treatment::a_reader_that_draws_no_treatments_answers_app_colours",
        reader_treatment::a_reader_that_draws_no_treatments_answers_app_colours as fn(),
    ),
    (
        "reader_under_header::a_card_placed_under_the_header_sits_between_it_and_the_body",
        reader_under_header::a_card_placed_under_the_header_sits_between_it_and_the_body as fn(),
    ),
    (
        "quote_folds::a_quote_is_folded_behind_its_line_count_and_opens_when_clicked",
        quote_folds::a_quote_is_folded_behind_its_line_count_and_opens_when_clicked as fn(),
    ),
    (
        "quote_folds::the_dialog_s_fold_line_opens_the_quote_it_names",
        quote_folds::the_dialog_s_fold_line_opens_the_quote_it_names as fn(),
    ),
    (
        "body_view_highlight::a_highlighted_range_is_drawn_over_its_rectangles_and_scrolled_into_view",
        body_view_highlight::a_highlighted_range_is_drawn_over_its_rectangles_and_scrolled_into_view
            as fn(),
    ),
    (
        "recipient_chips::choosing_a_suggestion_adds_a_chip_with_the_name_and_the_address",
        recipient_chips::choosing_a_suggestion_adds_a_chip_with_the_name_and_the_address as fn(),
    ),
    (
        "recipient_chips::a_chip_s_remove_button_takes_the_recipient_off",
        recipient_chips::a_chip_s_remove_button_takes_the_recipient_off as fn(),
    ),
    (
        "list_contract::the_list_output_stays_libtest_shaped",
        list_contract::the_list_output_stays_libtest_shaped as fn(),
    ),
    ("harness::an_empty_case", harness::an_empty_case as fn()),
    (
        "harness::an_empty_case_is_listed_and_runs",
        harness::an_empty_case_is_listed_and_runs as fn(),
    ),
    (
        "body_view_fallback::a_fallback_is_laid_out_as_a_plain_text_body",
        body_view_fallback::a_fallback_is_laid_out_as_a_plain_text_body as fn(),
    ),
    (
        "body_view_fallback::the_render_mode_line_says_a_body_fell_back",
        body_view_fallback::the_render_mode_line_says_a_body_fell_back as fn(),
    ),
    (
        "body_view_fallback::a_finished_render_is_shown_when_the_main_loop_was_late",
        body_view_fallback::a_finished_render_is_shown_when_the_main_loop_was_late as fn(),
    ),
    (
        "body_view_resets::a_message_shown_after_a_darkened_one_is_not_darkened",
        body_view_resets::a_message_shown_after_a_darkened_one_is_not_darkened as fn(),
    ),
    (
        "body_view_resets::a_message_shown_after_another_has_no_selection_and_no_focused_link",
        body_view_resets::a_message_shown_after_another_has_no_selection_and_no_focused_link
            as fn(),
    ),
    (
        "body_view_resets::a_message_shown_again_folds_as_it_was_sent",
        body_view_resets::a_message_shown_again_folds_as_it_was_sent as fn(),
    ),
    (
        "widgets_css::the_shared_sheet_dresses_the_shared_widgets",
        widgets_css::the_shared_sheet_dresses_the_shared_widgets as fn(),
    ),
    (
        "widgets_css::the_shared_sheet_dresses_the_account_form",
        widgets_css::the_shared_sheet_dresses_the_account_form as fn(),
    ),
    (
        "widgets_css::the_shared_sheet_brings_the_shared_metrics",
        widgets_css::the_shared_sheet_brings_the_shared_metrics as fn(),
    ),
    (
        "list_model_generic::a_list_of_another_row_type_is_windowed_filled_and_refreshed",
        list_model_generic::a_list_of_another_row_type_is_windowed_filled_and_refreshed as fn(),
    ),
    (
        "present_config::an_edit_reaches_the_app_and_a_broken_one_keeps_the_last_good_keys",
        present_config::an_edit_reaches_the_app_and_a_broken_one_keeps_the_last_good_keys as fn(),
    ),
    (
        "present_compose::dispatching_send_queues_the_draft_through_the_client",
        present_compose::dispatching_send_queues_the_draft_through_the_client as fn(),
    ),
    (
        "present_onboarding::the_credential_dialog_reads_the_account_and_saves_through_the_client",
        present_onboarding::the_credential_dialog_reads_the_account_and_saves_through_the_client
            as fn(),
    ),
    (
        "present_reading::fetched_images_come_back_under_the_documents_spelling",
        present_reading::fetched_images_come_back_under_the_documents_spelling as fn(),
    ),
    (
        "capture::a_window_the_compositor_never_showed_is_an_error",
        capture::a_window_the_compositor_never_showed_is_an_error as fn(),
    ),
    (
        "pickers::two_picks_the_second_preset_and_tab_focuses_the_date_entry",
        pickers::two_picks_the_second_preset_and_tab_focuses_the_date_entry as fn(),
    ),
    (
        "capture::an_open_popover_is_in_the_picture",
        capture::an_open_popover_is_in_the_picture as fn(),
    ),
    (
        "capture::a_capture_that_fails_leaves_no_file",
        capture::a_capture_that_fails_leaves_no_file as fn(),
    ),
    (
        "capture::a_presented_window_is_captured_without_the_caller_counting_frames",
        capture::a_presented_window_is_captured_without_the_caller_counting_frames as fn(),
    ),
    (
        "composer_attachments::attaching_shows_the_row_and_removing_cleans_it_up",
        composer_attachments::attaching_shows_the_row_and_removing_cleans_it_up as fn(),
    ),
    (
        "composer_autosave::typing_debounces_into_one_autosave_and_closing_flushes_what_is_pending",
        composer_autosave::typing_debounces_into_one_autosave_and_closing_flushes_what_is_pending as fn(),
    ),
    (
        "composer_autosave::saving_twice_carries_the_assigned_id_forward_into_the_second_save",
        composer_autosave::saving_twice_carries_the_assigned_id_forward_into_the_second_save as fn(),
    ),
    (
        "composer_confirms::the_composer_asks_before_the_two_things_it_cannot_take_back",
        composer_confirms::the_composer_asks_before_the_two_things_it_cannot_take_back as fn(),
    ),
    (
        "composer_document::the_body_round_trips_through_the_neutral_document",
        composer_document::the_body_round_trips_through_the_neutral_document as fn(),
    ),
    (
        "composer_focus::focus_lands_when_the_composer_opens_before_the_window_is_ever_mapped",
        composer_focus::focus_lands_when_the_composer_opens_before_the_window_is_ever_mapped as fn(),
    ),
    (
        "composer_focus::the_keyboard_walks_the_composer_in_a_defined_order",
        composer_focus::the_keyboard_walks_the_composer_in_a_defined_order as fn(),
    ),
    (
        "composer_host::a_composer_on_a_test_host_autosaves_and_sends",
        composer_host::a_composer_on_a_test_host_autosaves_and_sends as fn(),
    ),
    (
        "composer_inline_image::a_pasted_image_becomes_an_inline_attachment_and_renders_at_the_caret",
        composer_inline_image::a_pasted_image_becomes_an_inline_attachment_and_renders_at_the_caret as fn(),
    ),
    (
        "composer_markdown::a_draft_the_desktop_saves_carries_no_markdown",
        composer_markdown::a_draft_the_desktop_saves_carries_no_markdown as fn(),
    ),
    (
        "composer_recipients::typing_a_prefix_offers_suggestions_and_accepting_one_completes_it",
        composer_recipients::typing_a_prefix_offers_suggestions_and_accepting_one_completes_it as fn(),
    ),
    (
        "composer_recipients::revealing_cc_and_bcc_keeps_what_was_already_typed",
        composer_recipients::revealing_cc_and_bcc_keeps_what_was_already_typed as fn(),
    ),
    (
        "composer_recipient_select::destroying_a_composer_releases_recipient_completion",
        composer_recipient_select::destroying_a_composer_releases_recipient_completion as fn(),
    ),
    (
        "composer_recipient_select::clicking_a_suggestion_puts_that_one_in_the_field",
        composer_recipient_select::clicking_a_suggestion_puts_that_one_in_the_field as fn(),
    ),
    (
        "composer_recipient_select::return_commits_the_suggestion_the_popover_has_selected",
        composer_recipient_select::return_commits_the_suggestion_the_popover_has_selected as fn(),
    ),
    (
        "composer_markdown_source::switching_there_and_back_changes_nothing",
        composer_markdown_source::switching_there_and_back_changes_nothing as fn(),
    ),
    (
        "composer_markdown_source::the_caret_keeps_its_character_in_a_struck_word",
        composer_markdown_source::the_caret_keeps_its_character_in_a_struck_word as fn(),
    ),
    (
        "composer_markdown_source::bold_in_the_view_wraps_the_selection",
        composer_markdown_source::bold_in_the_view_wraps_the_selection as fn(),
    ),
    (
        "composer_markdown_source::every_now_phase_command_edits_the_markdown_in_the_view",
        composer_markdown_source::every_now_phase_command_edits_the_markdown_in_the_view as fn(),
    ),
    (
        "composer_markdown_source::the_quote_chip_goes_whole_and_comes_back",
        composer_markdown_source::the_quote_chip_goes_whole_and_comes_back as fn(),
    ),
    (
        "composer_markdown_source::the_quote_mark_cannot_be_pasted",
        composer_markdown_source::the_quote_mark_cannot_be_pasted as fn(),
    ),
    (
        "composer_markdown_source::a_ragged_table_is_reported_with_undo",
        composer_markdown_source::a_ragged_table_is_reported_with_undo as fn(),
    ),
    (
        "composer_markdown_source::a_session_in_the_view_is_one_undo_step",
        composer_markdown_source::a_session_in_the_view_is_one_undo_step as fn(),
    ),
    (
        "composer_markdown_source::a_draft_saved_in_the_view_reopens_in_it",
        composer_markdown_source::a_draft_saved_in_the_view_reopens_in_it as fn(),
    ),
    (
        "composer_markdown_source::the_rich_view_makes_a_table_at_the_caret",
        composer_markdown_source::the_rich_view_makes_a_table_at_the_caret as fn(),
    ),
    (
        "composer_markdown_source::the_strip_says_markdown",
        composer_markdown_source::the_strip_says_markdown as fn(),
    ),
    (
        "composer_remote_image::a_remote_image_is_a_row_and_nothing_is_fetched_until_the_press",
        composer_remote_image::a_remote_image_is_a_row_and_nothing_is_fetched_until_the_press as fn(),
    ),
    (
        "composer_remote_image::an_attached_image_takes_the_chips_place",
        composer_remote_image::an_attached_image_takes_the_chips_place as fn(),
    ),
    (
        "composer_remote_image::a_refusal_says_why_and_the_image_stays_a_link",
        composer_remote_image::a_refusal_says_why_and_the_image_stays_a_link as fn(),
    ),
    (
        "composer_remote_image::remove_turns_the_chip_into_a_link",
        composer_remote_image::remove_turns_the_chip_into_a_link as fn(),
    ),
    (
        "composer_remote_image::the_inline_chip_names_its_host_and_its_press_attaches_it",
        composer_remote_image::the_inline_chip_names_its_host_and_its_press_attaches_it as fn(),
    ),
    (
        "composer_remote_image::the_key_attaches_the_chip_at_the_caret",
        composer_remote_image::the_key_attaches_the_chip_at_the_caret as fn(),
    ),
    (
        "composer_remote_image::an_inline_picture_and_its_row_are_one_thing",
        composer_remote_image::an_inline_picture_and_its_row_are_one_thing as fn(),
    ),
    (
        "composer_remote_image::a_press_with_no_image_says_so",
        composer_remote_image::a_press_with_no_image_says_so as fn(),
    ),
    (
        "composer_native_conformance::every_script_in_the_conformance_table_leaves_its_draft_on_the_text_view",
        composer_native_conformance::every_script_in_the_conformance_table_leaves_its_draft_on_the_text_view
            as fn(),
    ),
    (
        "composer_resume::resuming_replaces_the_draft_the_composer_was_holding",
        composer_resume::resuming_replaces_the_draft_the_composer_was_holding as fn(),
    ),
    (
        "composer_resume::reopening_restores_the_formatting_and_the_attachments_too",
        composer_resume::reopening_restores_the_formatting_and_the_attachments_too as fn(),
    ),
    (
        "composer_resume::a_draft_holding_every_construct_reopens_as_the_same_document",
        composer_resume::a_draft_holding_every_construct_reopens_as_the_same_document as fn(),
    ),
    (
        "composer_resume::a_resumed_reply_carries_on_after_the_persons_words_not_in_the_attribution",
        composer_resume::a_resumed_reply_carries_on_after_the_persons_words_not_in_the_attribution
            as fn(),
    ),
    (
        "composer_schedule_send::ctrl_shift_return_opens_the_schedule_send_picker",
        composer_schedule_send::ctrl_shift_return_opens_the_schedule_send_picker as fn(),
    ),
    (
        "composer_signature_default::a_resolved_signature_wins_over_the_identity_s_own",
        composer_signature_default::a_resolved_signature_wins_over_the_identity_s_own as fn(),
    ),
    (
        "composer_size::an_oversize_draft_is_refused_before_it_reaches_the_send_handler",
        composer_size::an_oversize_draft_is_refused_before_it_reaches_the_send_handler as fn(),
    ),
    (
        "composer_toolbar::the_toolbar_reaches_the_registry_commands_and_reflects_the_caret",
        composer_toolbar::the_toolbar_reaches_the_registry_commands_and_reflects_the_caret as fn(),
    ),
    (
        "composer_toolbar::the_toolbar_offers_attaching_a_file",
        composer_toolbar::the_toolbar_offers_attaching_a_file as fn(),
    ),
    (
        "composer_toolbar::a_cap_sits_nearer_its_own_icon_than_the_next_button",
        composer_toolbar::a_cap_sits_nearer_its_own_icon_than_the_next_button as fn(),
    ),
    (
        "composer_toolbar::each_formatting_button_shows_its_key_from_the_keymap",
        composer_toolbar::each_formatting_button_shows_its_key_from_the_keymap as fn(),
    ),
    (
        "composer_tracking_notice::replying_to_a_tracking_link_shows_the_notice_and_a_same_domain_link_does_not",
        composer_tracking_notice::replying_to_a_tracking_link_shows_the_notice_and_a_same_domain_link_does_not as fn(),
    ),
    (
        "onboarding::a_repair_arrives_with_the_address_and_the_servers_already_filled_in",
        onboarding::a_repair_arrives_with_the_address_and_the_servers_already_filled_in as fn(),
    ),
    (
        "onboarding::a_disabled_browser_sign_in_says_what_it_waits_for",
        onboarding::a_disabled_browser_sign_in_says_what_it_waits_for as fn(),
    ),
    (
        "onboarding_enter::return_does_the_right_thing_in_every_field",
        onboarding_enter::return_does_the_right_thing_in_every_field as fn(),
    ),
    (
        "onboarding_sync_window::picking_a_window_updates_the_estimate_and_start_sync_fires_it",
        onboarding_sync_window::picking_a_window_updates_the_estimate_and_start_sync_fires_it as fn(),
    ),
    (
        "settings_accounts::accounts_render_as_rows_and_hide_when_there_are_none",
        settings_accounts::accounts_render_as_rows_and_hide_when_there_are_none as fn(),
    ),
    (
        "settings_accounts::flipping_the_switch_reports_the_account_and_the_new_state",
        settings_accounts::flipping_the_switch_reports_the_account_and_the_new_state as fn(),
    ),
    (
        "settings_accounts::the_context_menu_reaches_the_action_handler_with_the_right_account",
        settings_accounts::the_context_menu_reaches_the_action_handler_with_the_right_account as fn(),
    ),
    (
        "settings_accounts::a_refused_password_offers_a_new_one_on_its_row",
        settings_accounts::a_refused_password_offers_a_new_one_on_its_row as fn(),
    ),
    (
        "settings_accounts::an_account_row_says_when_its_search_index_is_being_rebuilt",
        settings_accounts::an_account_row_says_when_its_search_index_is_being_rebuilt as fn(),
    ),
    (
        "settings_accounts::the_default_account_says_so_and_the_others_do_not",
        settings_accounts::the_default_account_says_so_and_the_others_do_not as fn(),
    ),
    (
        "settings_account_detail::activating_a_row_opens_the_detail_view_with_its_current_settings",
        settings_account_detail::activating_a_row_opens_the_detail_view_with_its_current_settings as fn(),
    ),
    (
        "settings_account_detail::the_form_appears_under_the_list_rather_than_in_place_of_it",
        settings_account_detail::the_form_appears_under_the_list_rather_than_in_place_of_it as fn(),
    ),
    (
        "settings_account_detail::editing_the_display_name_reports_the_account_and_the_new_value",
        settings_account_detail::editing_the_display_name_reports_the_account_and_the_new_value as fn(),
    ),
    (
        "settings_account_detail::the_detail_view_offers_the_accounts_signatures_and_starts_on_its_default",
        settings_account_detail::the_detail_view_offers_the_accounts_signatures_and_starts_on_its_default as fn(),
    ),
    (
        "settings_account_detail::an_account_with_signatures_and_no_default_opens_on_none",
        settings_account_detail::an_account_with_signatures_and_no_default_opens_on_none as fn(),
    ),
    (
        "settings_account_detail::an_account_with_no_signatures_gets_no_picker_at_all",
        settings_account_detail::an_account_with_no_signatures_gets_no_picker_at_all as fn(),
    ),
    (
        "settings_account_detail::choosing_a_signature_reports_the_account_and_the_choice",
        settings_account_detail::choosing_a_signature_reports_the_account_and_the_choice as fn(),
    ),
    (
        "settings_account_detail::opening_an_account_reports_no_edit_of_its_own",
        settings_account_detail::opening_an_account_reports_no_edit_of_its_own as fn(),
    ),
    (
        "settings_account_detail::test_connection_reports_the_account_and_then_shows_what_happened",
        settings_account_detail::test_connection_reports_the_account_and_then_shows_what_happened as fn(),
    ),
    (
        "settings_account_detail::the_mailboxes_group_offers_automatic_first_and_names_what_it_resolved_to",
        settings_account_detail::the_mailboxes_group_offers_automatic_first_and_names_what_it_resolved_to as fn(),
    ),
    (
        "settings_account_detail::signatures_can_be_added_edited_and_deleted_from_the_detail_view",
        settings_account_detail::signatures_can_be_added_edited_and_deleted_from_the_detail_view as fn(),
    ),
    (
        "settings_account_detail::picking_a_folder_for_a_role_reports_the_account_and_the_path",
        settings_account_detail::picking_a_folder_for_a_role_reports_the_account_and_the_path as fn(),
    ),
    (
        "settings_account_detail::a_mapping_the_server_no_longer_has_is_shown_rather_than_dropped",
        settings_account_detail::a_mapping_the_server_no_longer_has_is_shown_rather_than_dropped as fn(),
    ),
    (
        "settings_account_detail::an_account_with_no_folders_yet_says_so_instead_of_offering_nothing",
        settings_account_detail::an_account_with_no_folders_yet_says_so_instead_of_offering_nothing as fn(),
    ),
    (
        "settings_account_detail::a_role_the_server_refused_to_create_says_so_and_says_why",
        settings_account_detail::a_role_the_server_refused_to_create_says_so_and_says_why as fn(),
    ),
    (
        "settings_agents::the_pane_lists_what_is_shared_and_revoking_takes_one_back",
        settings_agents::the_pane_lists_what_is_shared_and_revoking_takes_one_back as fn(),
    ),
    (
        "settings_agents::revoke_all_leaves_nothing_shared_and_says_so",
        settings_agents::revoke_all_leaves_nothing_shared_and_says_so as fn(),
    ),
    (
        "settings_agents::opening_the_pane_asks_for_the_activity_and_draws_it",
        settings_agents::opening_the_pane_asks_for_the_activity_and_draws_it as fn(),
    ),
    (
        "settings_agents::a_file_that_will_not_parse_revokes_nothing",
        settings_agents::a_file_that_will_not_parse_revokes_nothing as fn(),
    ),
    (
        "settings_filters::filters_render_as_rows_and_hide_when_there_are_none",
        settings_filters::filters_render_as_rows_and_hide_when_there_are_none as fn(),
    ),
    (
        "settings_filters::a_pinned_search_shows_the_key_that_runs_it",
        settings_filters::a_pinned_search_shows_the_key_that_runs_it as fn(),
    ),
    (
        "settings_filters::toggling_pinned_writes_straight_to_the_buffer",
        settings_filters::toggling_pinned_writes_straight_to_the_buffer as fn(),
    ),
    (
        "settings_frame::exactly_one_pane_is_ever_on_screen",
        settings_frame::exactly_one_pane_is_ever_on_screen as fn(),
    ),
    (
        "settings_frame::the_sidebar_selection_is_what_chooses_the_pane",
        settings_frame::the_sidebar_selection_is_what_chooses_the_pane as fn(),
    ),
    (
        "settings_frame::the_frame_is_identical_on_every_pane",
        settings_frame::the_frame_is_identical_on_every_pane as fn(),
    ),
    (
        "settings_frame::finding_a_setting_narrows_the_sidebar_to_the_panes_that_have_it",
        settings_frame::finding_a_setting_narrows_the_sidebar_to_the_panes_that_have_it as fn(),
    ),
    (
        "settings_keys::rows_render_one_per_command_with_its_current_binding",
        settings_keys::rows_render_one_per_command_with_its_current_binding as fn(),
    ),
    (
        "settings_keys::recording_a_sequence_writes_it_to_the_buffer",
        settings_keys::recording_a_sequence_writes_it_to_the_buffer as fn(),
    ),
    (
        "settings_keys::a_taken_key_is_asked_about_and_moving_it_spares_its_holders_other_keys",
        settings_keys::a_taken_key_is_asked_about_and_moving_it_spares_its_holders_other_keys as fn(),
    ),
    (
        "settings_keys::reset_gives_one_command_its_default_back",
        settings_keys::reset_gives_one_command_its_default_back as fn(),
    ),
    (
        "settings_keys::the_key_a_rebind_changes_comes_first_and_its_alternates_follow_it",
        settings_keys::the_key_a_rebind_changes_comes_first_and_its_alternates_follow_it as fn(),
    ),
    (
        "settings_keys::backspace_on_a_changed_key_resets_it_and_the_reset_wears_backspace",
        settings_keys::backspace_on_a_changed_key_resets_it_and_the_reset_wears_backspace as fn(),
    ),
    (
        "settings_keys::a_held_first_key_still_says_escape_cancels",
        settings_keys::a_held_first_key_still_says_escape_cancels as fn(),
    ),
    (
        "settings_keys::the_footer_says_valid_once",
        settings_keys::the_footer_says_valid_once as fn(),
    ),
    (
        "settings_keys::find_a_setting_narrows_the_shortcuts_to_the_commands_it_names",
        settings_keys::find_a_setting_narrows_the_shortcuts_to_the_commands_it_names as fn(),
    ),
    (
        "settings_privacy::allowed_senders_render_as_rows_and_hide_when_there_are_none",
        settings_privacy::allowed_senders_render_as_rows_and_hide_when_there_are_none as fn(),
    ),
    (
        "settings_privacy::the_gnupg_switch_writes_the_config_asks_the_host_and_shows_what_it_read",
        settings_privacy::the_gnupg_switch_writes_the_config_asks_the_host_and_shows_what_it_read as fn(),
    ),
    (
        "settings_privacy::revoking_a_sender_removes_its_row_and_persists",
        settings_privacy::revoking_a_sender_removes_its_row_and_persists as fn(),
    ),
    (
        "settings_privacy::no_activations_hides_the_unsubscribe_section_and_shows_the_empty_state",
        settings_privacy::no_activations_hides_the_unsubscribe_section_and_shows_the_empty_state as fn(),
    ),
    (
        "settings_privacy::the_read_receipt_count_states_the_number_and_says_none_are_sent",
        settings_privacy::the_read_receipt_count_states_the_number_and_says_none_are_sent as fn(),
    ),
    (
        "settings_model::the_gtk_app_offers_none_and_your_own_runtime_and_shows_the_file",
        settings_model::the_gtk_app_offers_none_and_your_own_runtime_and_shows_the_file as fn(),
    ),
    (
        "settings_model::choosing_none_removes_the_model_table_and_leaves_the_rest",
        settings_model::choosing_none_removes_the_model_table_and_leaves_the_rest as fn(),
    ),
    (
        "settings_model::a_runtime_is_written_on_return_and_another_computer_is_refused_in_words",
        settings_model::a_runtime_is_written_on_return_and_another_computer_is_refused_in_words as fn(),
    ),
    (
        "settings_model::a_file_that_says_system_selects_nothing_and_says_why",
        settings_model::a_file_that_says_system_selects_nothing_and_says_why as fn(),
    ),
    (
        "settings_model::the_model_pane_says_why_filing_stopped_while_the_switch_is_on",
        settings_model::the_model_pane_says_why_filing_stopped_while_the_switch_is_on as fn(),
    ),
    (
        "settings_model::the_filing_switch_writes_its_line_and_turns_the_notice_off_and_keeps_it_off",
        settings_model::the_filing_switch_writes_its_line_and_turns_the_notice_off_and_keeps_it_off as fn(),
    ),
    (
        "settings_model::turning_filing_off_leaves_the_keyboard_on_the_switch",
        settings_model::turning_filing_off_leaves_the_keyboard_on_the_switch as fn(),
    ),
    (
        "settings_model::without_a_model_there_is_no_filing_switch",
        settings_model::without_a_model_there_is_no_filing_switch as fn(),
    ),
    (
        "settings_model::the_model_pane_says_how_far_the_meaning_index_has_read_while_semantic_search_is_on",
        settings_model::the_model_pane_says_how_far_the_meaning_index_has_read_while_semantic_search_is_on as fn(),
    ),
    (
        "settings_sync::the_local_store_box_follows_the_accounts_and_their_weights",
        settings_sync::the_local_store_box_follows_the_accounts_and_their_weights as fn(),
    ),
    (
        "settings_unsubscribe::the_control_defaults_to_archive_and_choosing_delete_writes_one_key",
        settings_unsubscribe::the_control_defaults_to_archive_and_choosing_delete_writes_one_key
            as fn(),
    ),
    (
        "settings_words::a_sentence_shows_its_rules_in_words_and_only_return_saves_them",
        settings_words::a_sentence_shows_its_rules_in_words_and_only_return_saves_them as fn(),
    ),
    (
        "settings_unsubscribe::a_file_that_says_delete_shows_delete",
        settings_unsubscribe::a_file_that_says_delete_shows_delete as fn(),
    ),
    (
        "settings_sync::emptying_junk_and_trash_is_off_and_chosen_per_folder",
        settings_sync::emptying_junk_and_trash_is_off_and_chosen_per_folder as fn(),
    ),
    (
        "settings_sync::pressing_manual_writes_straight_to_the_buffer_and_leaves_the_rest_alone",
        settings_sync::pressing_manual_writes_straight_to_the_buffer_and_leaves_the_rest_alone as fn(),
    ),
    (
        "settings_sync::typing_new_roles_and_pressing_enter_writes_the_new_list",
        settings_sync::typing_new_roles_and_pressing_enter_writes_the_new_list as fn(),
    ),
    (
        "body_view::a_snapshot_fills_the_view_and_scrolls_with_it",
        body_view::a_snapshot_fills_the_view_and_scrolls_with_it as fn(),
    ),
    (
        "body_view::no_frame_shows_only_the_ground",
        body_view::no_frame_shows_only_the_ground as fn(),
    ),
    (
        "body_view::a_render_past_its_deadline_shows_the_plain_text",
        body_view::a_render_past_its_deadline_shows_the_plain_text as fn(),
    ),
    (
        "body_view::a_very_tall_message_scrolls_to_its_end_within_budget",
        body_view::a_very_tall_message_scrolls_to_its_end_within_budget as fn(),
    ),
    (
        "body_view_a11y::the_accessible_text_is_the_text_index",
        body_view_a11y::the_accessible_text_is_the_text_index as fn(),
    ),
    (
        "body_view_find::find_highlights_steps_and_survives_a_re_render",
        body_view_find::find_highlights_steps_and_survives_a_re_render as fn(),
    ),
    (
        "body_view_select::a_drag_across_cells_selects_and_copies_them_as_rows",
        body_view_select::a_drag_across_cells_selects_and_copies_them_as_rows as fn(),
    ),
    (
        "body_view_select::double_and_triple_clicks_select_a_word_and_a_line",
        body_view_select::double_and_triple_clicks_select_a_word_and_a_line as fn(),
    ),
    (
        "body_view_select::links_are_followed_by_pointer_and_keyboard",
        body_view_select::links_are_followed_by_pointer_and_keyboard as fn(),
    ),
    (
        "body_view_select::clicking_a_fold_opens_it",
        body_view_select::clicking_a_fold_opens_it as fn(),
    ),
    (
        "body_view_select::a_page_is_one_real_page",
        body_view_select::a_page_is_one_real_page as fn(),
    ),
    (
        "body_view_theme::a_theme_change_re_renders_once_and_keeps_the_place",
        body_view_theme::a_theme_change_re_renders_once_and_keeps_the_place as fn(),
    ),
    (
        "body_view_zoom::zoom_steps_keep_the_place_and_the_selection",
        body_view_zoom::zoom_steps_keep_the_place_and_the_selection as fn(),
    ),
    (
        "body_view_zoom::a_pinch_snaps_to_a_step_and_renders_once",
        body_view_zoom::a_pinch_snaps_to_a_step_and_renders_once as fn(),
    ),
    (
        "reader_fallback::a_message_past_its_deadline_shows_its_own_text",
        reader_fallback::a_message_past_its_deadline_shows_its_own_text as fn(),
    ),
    (
        "reader_fonts::the_faces_are_the_readers_own_and_not_carried_by_the_document",
        reader_fonts::the_faces_are_the_readers_own_and_not_carried_by_the_document as fn(),
    ),
    (
        "reader_fonts::a_warmed_reader_draws_its_first_message_in_full",
        reader_fonts::a_warmed_reader_draws_its_first_message_in_full as fn(),
    ),
    (
        "reader_teardown::a_dropped_reader_releases_its_view",
        reader_teardown::a_dropped_reader_releases_its_view as fn(),
    ),
    (
        "reader_teardown::readers_do_not_accumulate_views",
        reader_teardown::readers_do_not_accumulate_views as fn(),
    ),
    (
        "reader_scroll::page_down_and_page_up_move_a_screen_at_a_time",
        reader_scroll::page_down_and_page_up_move_a_screen_at_a_time as fn(),
    ),
    (
        "reader_scroll::a_new_message_resets_the_scroll_position",
        reader_scroll::a_new_message_resets_the_scroll_position as fn(),
    ),
    (
        "reader_scroll::paging_with_nothing_open_does_nothing",
        reader_scroll::paging_with_nothing_open_does_nothing as fn(),
    ),
    (
        "reader_anchor::showing_a_messages_images_keeps_its_place",
        reader_anchor::showing_a_messages_images_keeps_its_place as fn(),
    ),
    (
        "reader_notices::the_body_starts_at_the_same_place_whatever_the_notices",
        reader_notices::the_body_starts_at_the_same_place_whatever_the_notices as fn(),
    ),
    (
        "reader_notices::a_sender_warning_is_one_line_and_does_not_outlast_its_message",
        reader_notices::a_sender_warning_is_one_line_and_does_not_outlast_its_message as fn(),
    ),
    (
        "reader_notices::every_notice_action_carries_its_key",
        reader_notices::every_notice_action_carries_its_key as fn(),
    ),
    (
        "reader_corpus::the_reader_renders_and_hardens_the_corpus",
        reader_corpus::the_reader_renders_and_hardens_the_corpus as fn(),
    ),
    (
        "reader_corpus::the_counters_see_what_the_reader_actually_does",
        reader_corpus::the_counters_see_what_the_reader_actually_does as fn(),
    ),
    (
        "reader_corpus::a_new_reader_loads_nothing_until_it_is_asked_to",
        reader_corpus::a_new_reader_loads_nothing_until_it_is_asked_to as fn(),
    ),
    (
        "list_model::a_refresh_asked_while_the_top_is_on_its_way_reads_it_again",
        list_model::a_refresh_asked_while_the_top_is_on_its_way_reads_it_again as fn(),
    ),
    (
        "list_model::an_empty_list_has_nothing_in_it",
        list_model::an_empty_list_has_nothing_in_it as fn(),
    ),
    (
        "list_model::pointing_at_a_folder_costs_nothing_until_a_row_is_read",
        list_model::pointing_at_a_folder_costs_nothing_until_a_row_is_read as fn(),
    ),
    (
        "list_model::a_row_that_is_not_here_yet_is_a_placeholder_and_a_request",
        list_model::a_row_that_is_not_here_yet_is_a_placeholder_and_a_request as fn(),
    ),
    (
        "list_model::a_page_is_never_asked_for_twice",
        list_model::a_page_is_never_asked_for_twice as fn(),
    ),
    (
        "list_model::scrolling_a_hundred_thousand_messages_keeps_memory_flat",
        list_model::scrolling_a_hundred_thousand_messages_keeps_memory_flat as fn(),
    ),
    (
        "list_model::the_pages_that_go_are_the_ones_nobody_is_looking_at",
        list_model::the_pages_that_go_are_the_ones_nobody_is_looking_at as fn(),
    ),
    (
        "list_model::a_redelivered_page_keeps_the_row_objects_it_already_had",
        list_model::a_redelivered_page_keeps_the_row_objects_it_already_had as fn(),
    ),
    (
        "list_model::a_flag_change_touches_one_row_and_nothing_else",
        list_model::a_flag_change_touches_one_row_and_nothing_else as fn(),
    ),
    (
        "list_model::a_message_that_is_not_on_screen_needs_no_update",
        list_model::a_message_that_is_not_on_screen_needs_no_update as fn(),
    ),
    (
        "list_model::new_mail_arrives_as_an_insertion_at_the_top",
        list_model::new_mail_arrives_as_an_insertion_at_the_top as fn(),
    ),
    (
        "list_model::nothing_happens_when_no_mail_arrives",
        list_model::nothing_happens_when_no_mail_arrives as fn(),
    ),
    (
        "list_model::a_shrinking_folder_drops_the_rows_that_went",
        list_model::a_shrinking_folder_drops_the_rows_that_went as fn(),
    ),
    (
        "list_model::switching_folders_forgets_the_one_before",
        list_model::switching_folders_forgets_the_one_before as fn(),
    ),
    (
        "list_model::a_reordered_list_is_asked_for_again_from_the_top",
        list_model::a_reordered_list_is_asked_for_again_from_the_top as fn(),
    ),
    (
        "list_model::there_is_nothing_past_the_end",
        list_model::there_is_nothing_past_the_end as fn(),
    ),
    (
        "list_model::the_model_can_say_which_page_holds_a_message",
        list_model::the_model_can_say_which_page_holds_a_message as fn(),
    ),
    (
        "list_model::the_model_can_say_where_a_resident_message_sits",
        list_model::the_model_can_say_where_a_resident_message_sits as fn(),
    ),
    (
        "list_model::a_source_that_answers_too_soon_is_held_until_it_is_safe",
        list_model::a_source_that_answers_too_soon_is_held_until_it_is_safe as fn(),
    ),
    (
        "list_model::a_held_delivery_is_not_postponed_by_a_window_that_is_repainting",
        list_model::a_held_delivery_is_not_postponed_by_a_window_that_is_repainting as fn(),
    ),
    (
        "list_model::giving_up_a_first_page_there_is_none_of_ends_the_wait",
        list_model::giving_up_a_first_page_there_is_none_of_ends_the_wait as fn(),
    ),
    (
        "list_recycling::a_list_view_builds_a_bounded_window_however_big_the_model_is",
        list_recycling::a_list_view_builds_a_bounded_window_however_big_the_model_is as fn(),
    ),
    (
        "one_allowlist::two_readers_in_one_app_see_one_always_allow",
        one_allowlist::two_readers_in_one_app_see_one_always_allow as fn(),
    ),
    (
        "one_allowlist::a_revoke_in_settings_reaches_the_apps_readers",
        one_allowlist::a_revoke_in_settings_reaches_the_apps_readers as fn(),
    ),
    (
        "small_widgets::a_keycap_shows_the_key_or_nothing_at_all",
        small_widgets::a_keycap_shows_the_key_or_nothing_at_all as fn(),
    ),
    (
        "small_widgets::an_action_bar_dispatches_the_command_its_cap_advertises",
        small_widgets::an_action_bar_dispatches_the_command_its_cap_advertises as fn(),
    ),
    (
        "small_widgets::a_notice_never_wraps_however_long_the_sentence",
        small_widgets::a_notice_never_wraps_however_long_the_sentence as fn(),
    ),
    (
        "small_widgets::a_notice_overflow_replaces_rather_than_appends",
        small_widgets::a_notice_overflow_replaces_rather_than_appends as fn(),
    ),
    (
        "small_widgets::a_notice_survives_an_overflow_entry_that_rebuilds_the_menu",
        small_widgets::a_notice_survives_an_overflow_entry_that_rebuilds_the_menu as fn(),
    ),
    (
        "small_widgets::the_blocked_images_notice_counts_and_elides",
        small_widgets::the_blocked_images_notice_counts_and_elides as fn(),
    ),
    (
        "source_headers::a_long_header_value_wraps_under_its_own_column_not_under_the_names",
        source_headers::a_long_header_value_wraps_under_its_own_column_not_under_the_names
            as fn(),
    ),
    (
        "checkrow::showing_the_files_value_is_not_changing_it",
        checkrow::showing_the_files_value_is_not_changing_it as fn(),
    ),
    (
        "checkrow::a_person_toggling_it_is_reported_once",
        checkrow::a_person_toggling_it_is_reported_once as fn(),
    ),
    (
        "segmented::setting_the_value_moves_the_group_without_reporting_a_change",
        segmented::setting_the_value_moves_the_group_without_reporting_a_change as fn(),
    ),
    (
        "segmented::pressing_a_segment_reports_it_exactly_once",
        segmented::pressing_a_segment_reports_it_exactly_once as fn(),
    ),
    (
        "segmented::pressing_the_active_segment_changes_nothing",
        segmented::pressing_the_active_segment_changes_nothing as fn(),
    ),
    (
        "toast::the_undo_toast_coalesces_and_offers_undo_only_when_there_is_something_to_undo",
        toast::the_undo_toast_coalesces_and_offers_undo_only_when_there_is_something_to_undo as fn(),
    ),
    (
        "toast_tone_and_undo::a_toast_says_its_tone_and_whether_it_offers_undo",
        toast_tone_and_undo::a_toast_says_its_tone_and_whether_it_offers_undo as fn(),
    ),
    (
        "first_frame::work_deferred_to_the_first_frame_runs_even_if_the_window_is_up",
        first_frame::work_deferred_to_the_first_frame_runs_even_if_the_window_is_up as fn(),
    ),
    (
        "components::every_settings_heading_keeps_one_rhythm",
        components::every_settings_heading_keeps_one_rhythm as fn(),
    ),
];

fn close_all_windows() {
    use gtk::prelude::*;
    if !gtk::is_initialized() {
        return;
    }
    let toplevels = gtk::Window::toplevels();
    let windows: Vec<gtk::Window> = (0..toplevels.n_items())
        .filter_map(|item| toplevels.item(item))
        .filter_map(|object| object.downcast::<gtk::Window>().ok())
        .collect();
    for window in windows {
        window.destroy();
    }
    while gtk::glib::MainContext::default().iteration(false) {}
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|a| a == "--list") {
        // A process-per-test runner asks for `--ignored` after the full list; answering with the
        // full list tells it everything is ignored and it runs nothing.
        let only_ignored = arguments.iter().any(|a| a == "--ignored");
        for (name, _) in CASES {
            if !only_ignored || IGNORED.contains(name) {
                println!("{name}: test");
            }
        }
        // Terse output is machine-readable: names only; the count is for the non-terse form.
        if !arguments.iter().any(|a| a == "terse") {
            println!();
            println!("{} tests, 0 benchmarks", CASES.len());
        }
        return;
    }
    // `--exact` means a whole test name; without it a name that is a prefix of another would run
    // both.
    let exact = arguments.iter().any(|a| a == "--exact");
    let run_ignored_only = arguments.iter().any(|a| a == "--ignored");
    let filters: Vec<&str> = arguments
        .iter()
        .filter(|a| !a.starts_with('-'))
        .map(|s| s.as_str())
        .collect();

    // A case that needs a display is skipped once, here; display_required is what fails CI without one.
    let display = adw::init().is_ok() && gtk::gdk::Display::default().is_some();
    if !display {
        eprintln!("skipping: no display (see scripts/test-headless.sh --status)");
    }

    let mut failed = Vec::new();
    let mut ran = 0usize;
    for (name, case) in CASES {
        let matched = filters
            .iter()
            .any(|f| if exact { *name == *f } else { name.contains(f) });
        if !filters.is_empty() && !matched {
            continue;
        }
        if IGNORED.contains(name) && filters.is_empty() && !run_ignored_only {
            continue;
        }
        ran += 1;
        if !display && !name.starts_with("display_required::") {
            println!("test {name} ... ok (skipped: no display)");
            continue;
        }
        println!("test {name} ...");
        if std::panic::catch_unwind(case).is_err() {
            println!("test {name} ... FAILED");
            failed.push(*name);
        } else {
            println!("test {name} ... ok");
        }
        close_all_windows();
    }
    if failed.is_empty() {
        println!("\ntest result: ok. {ran} passed; 0 failed");
    } else {
        println!("\nfailures:");
        for name in &failed {
            println!("    {name}");
        }
        println!(
            "\ntest result: FAILED. {} passed; {} failed",
            ran - failed.len(),
            failed.len()
        );
        std::process::exit(101);
    }
}
