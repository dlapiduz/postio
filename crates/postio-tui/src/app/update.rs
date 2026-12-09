//! Pure `App` state transition function (`Input -> Vec<Effect>`).

use super::*;

pub fn update(app: &mut App, input: Input) -> Vec<Effect> {
    let mut effects = match input {
        Input::Resize(width, height) => {
            app.size = (width, height);
            vec![Effect::Redraw]
        }
        Input::Key(key) if app.keys.is_primary(&key, postio_core::CommandId::Quit) => app.quit(),
        Input::Key(key) if app.focus == Focus::Keys => app.keys_key(&key),
        Input::Key(key) if app.open.menu.is_some() && app.focus == Focus::Reader => {
            app.menu_key(&key)
        }
        Input::Key(key) if app.open.find.is_some() && app.focus == Focus::Reader => {
            app.find_key(&key)
        }
        Input::Key(key) if app.surfaces.confirm.is_some() => app.confirm_key(&key),
        Input::Key(key) if app.surfaces.proposal.is_some() => app.proposal_key(&key),
        Input::Key(key) if app.focus == Focus::FirstRun => app.first_run_key(&key),
        Input::Key(key) if app.focus == Focus::Settings => app.settings_key(&key),
        Input::Key(key) if app.focus == Focus::Composer => app.composer_key(&key),
        Input::Key(key) if app.focus == Focus::Bar => app.bar_key(&key),
        Input::Key(key) if app.focus == Focus::Folders => app.folders_key(&key),
        Input::Key(key) if app.focus == Focus::Picker => app.picker_key(&key),
        Input::Key(key) if app.focus == Focus::Palette => app.palette_key(&key),
        Input::Key(key) if app.focus == Focus::Filtered => app.filtered_key(&key),
        Input::Key(key) if app.focus == Focus::Digest => app.digest_key(&key),
        Input::Key(key) if app.focus == Focus::Calendar => app.calendar_key(&key),
        Input::Key(key) if app.focus == Focus::Today => app.today_key(&key),
        Input::Key(key) if app.focus == Focus::Rules => app.rules_key(&key),
        Input::Key(key) if app.focus == Focus::RuleDialog => app.rule_key(&key),
        Input::Key(key) if app.focus == Focus::Capture => app.capture_key(&key),
        Input::Key(key) => match app.keys.press(&key, app.key_context(), false) {
            Outcome::Command(id) => app.command(&id),
            Outcome::Pending(_) | Outcome::Unhandled => Vec::new(),
        },
        Input::FocusReply(ticket, reply) => app.tell(postio_focus::Input::Reply(ticket, reply)),
        Input::SearchSaved(saved) => app.tell(postio_focus::Input::SearchSaved(saved)),
        Input::FocusTimer(token) => app.tell(postio_focus::Input::Timer(token)),
        Input::ClockTick => app.clock_tick(),
        Input::HourCycle(cycle) => app.hour_cycle(cycle),
        Input::Host(event) => app.hear(&event),
        Input::Answer(answer) => app.rules_answered(answer),
        Input::Places(contents) => {
            let mut effects = app.fill_places(&contents);
            effects.extend(app.rules_reread());
            effects
        }
        Input::PartWritten { written, open } => match written {
            Ok(path) if open => {
                let mut effects = app.say(&format!("Opening {}", path.display()));
                effects.push(Effect::Launch(path));
                effects
            }
            Ok(path) => app.say(&format!("Saved {}", path.display())),
            Err(reason) => app.say(&reason),
        },
        Input::NoticeDue { generation } => {
            if generation == app.notice_generation && app.notice.take().is_some() {
                app.notice_undo = None;
                app.notice_offer = None;
                vec![Effect::Redraw]
            } else {
                Vec::new()
            }
        }
        Input::Source { message, view } => app.source_read(message, view),
        Input::Imported(imported) => match imported {
            Ok(imported) if imported.keys == 0 => app.say(postio_ui::source::NO_KEY_ATTACHED),
            Ok(imported) => app.say(&postio_ui::source::imported_line(&imported)),
            Err(error) => app.say(&error),
        },
        Input::DwellDue {
            generation,
            message,
        } => app.dwelt(generation, message),
        Input::SignatureSaved(saved) => match saved {
            Ok(()) => vec![Effect::RefreshPlaces, Effect::Redraw],
            Err(reason) => app.say(&reason),
        },
        Input::Embedding(progress) => {
            app.embedding = progress;
            vec![Effect::Redraw]
        }
        Input::Privacy { log, connections } => {
            app.privacy = Some(Privacy { log, connections });
            vec![Effect::Redraw]
        }
        Input::DraftSaved {
            generation,
            composition,
            saved,
        } => {
            let told = match &saved {
                Ok(id) => {
                    if let Some(composer) = app.composer.as_mut()
                        && composer.generation() == generation
                    {
                        composer.adopt_id(*id);
                        app.saved_at = Some(jiff::Timestamp::now());
                    }
                    Ok(true)
                }
                Err(reason) => Err(reason.clone()),
            };
            match composition {
                Some(composition) => app.tell(postio_focus::Input::DraftSaved {
                    composition,
                    saved: told,
                }),
                None => match saved {
                    Ok(_) => Vec::new(),
                    Err(reason) => app.say(&reason),
                },
            }
        }
        Input::Edited { generation, edited } => match (edited, app.composer.as_mut()) {
            (Ok(markdown), Some(composer)) if composer.generation() == generation => {
                composer.replace_body(&markdown);
                app.edited()
            }
            (Ok(_), _) => app.say("The draft closed while it was in the editor"),
            (Err(reason), _) => app.say(&format!("The editor did not save: {reason}")),
        },
        Input::ClipboardImage(read) => match read {
            Ok(Some(bytes)) => vec![Effect::InlineImage {
                bytes,
                mime_type: "image/png".to_owned(),
            }],
            Ok(None) => app.say("There is no image on the clipboard"),
            Err(reason) => app.say(&reason),
        },
        Input::RemoteImage {
            generation,
            href,
            outcome,
        } => match app.composer.as_mut() {
            Some(composer) if composer.generation() == generation => {
                composer.settle_remote(&href, outcome);
                app.edited()
            }
            _ => Vec::new(),
        },
        Input::InlineStored(stored) => match (stored, app.composer.as_mut()) {
            (Some(image), Some(composer)) => {
                let label = image
                    .content_id
                    .as_deref()
                    .map(|id| format!("![image](cid:{id})"));
                composer.attach(image);
                if let Some(label) = label {
                    composer.insert(&label);
                }
                app.edited()
            }
            (Some(_), None) => app.say("The draft closed before the image was stored"),
            (None, _) => app.say("The image could not be stored"),
        },
        Input::Discovered(found) => {
            if let Some(first_run) = app.first_run.as_mut() {
                match found {
                    Ok(status) => first_run.discovered(status),
                    Err(_) => first_run
                        .discovered(postio_ui::onboarding::Status::Manual { suggestion: None }),
                }
            }
            vec![Effect::Redraw]
        }
        Input::Consent(consent) => {
            let Some(first_run) = app.first_run.as_mut() else {
                return vec![Effect::Redraw];
            };
            match consent {
                Ok(sign_in) => {
                    first_run.consent(sign_in);
                    vec![Effect::FinishOAuth(first_run.address()), Effect::Redraw]
                }
                Err(sentence) => {
                    first_run.failed(sentence);
                    vec![Effect::Redraw]
                }
            }
        }
        Input::AccountAdded(added) => {
            if let Some(first_run) = app.first_run.as_mut() {
                match added {
                    Ok(()) if first_run.repairing() => {
                        app.first_run = None;
                        app.focus = if app.settings.is_some() {
                            Focus::Settings
                        } else {
                            Focus::List
                        };
                        return app.say("Signed in again");
                    }
                    Ok(()) => first_run.added(),
                    Err(sentence) => first_run.failed(sentence),
                }
            }
            vec![Effect::Redraw]
        }
        Input::Pointer(pointer) if app.mouse => app.pointer(pointer),
        Input::Pointer(_) => Vec::new(),
        Input::ConfigEdited(edited) => {
            let mut effects = match edited {
                Ok(()) => app.say("Saved — config.toml is read again"),
                Err(reason) => app.say(&format!("The editor did not save: {reason}")),
            };
            effects.push(Effect::RefreshPlaces);
            effects
        }
        Input::Paste(pasted) => app.paste(&pasted),
        Input::Attached { path, attached } => match (attached, app.composer.as_mut()) {
            (Some(attachment), Some(composer)) => {
                composer.attach(attachment);
                app.edited()
            }
            (Some(_), None) => app.say("The draft closed before the file was attached"),
            (None, _) => app.say(&format!(
                "Could not attach {}: it could not be read",
                crate::paths::name_of(&path)
            )),
        },
        Input::Notified(notification) => {
            let safe = |text: &str| postio_ui::terminal::SafeText::new(text).to_string();
            let (title, body) = (safe(&notification.title), safe(&notification.body));
            let mut effects = app.say(&format!("New mail — {title}: {body}"));
            effects.push(Effect::DesktopNotify { title, body });
            effects
        }
        Input::Recipients { prefix, found } => {
            if let Some(composer) = app.composer.as_mut() {
                composer.offer(&prefix, found);
            }
            vec![Effect::Redraw]
        }
        Input::Queued { at, queued } => match queued {
            Ok(draft) => app.tell(postio_focus::Input::SendQueued { draft, at }),
            Err(reason) => app.say(&format!(
                "Not sent: {reason}. The draft is still in Drafts."
            )),
        },
        Input::Resumed { found, failure } => match found {
            Some(draft) => {
                let mut effects = app.compose(*draft);
                if let Some(reason) = failure {
                    effects.extend(app.say(&format!("Not sent — {reason}")));
                }
                effects
            }
            None => app.say("That draft is not on this device, or is already sending"),
        },
        Input::ReplySource { kind, found } => match found.map(|found| *found) {
            Some((message, account)) => {
                app.compose(postio_body::replying::reply_draft(kind, &message, &account))
            }
            None => app.say("That message could not be read to reply to"),
        },
        Input::Unsubscribed { message, answer } => match answer {
            Ok(name) => vec![Effect::ReadListMail { message, name }],
            Err(reason) => app.say(&reason),
        },
        Input::Described { name, found } => app.described(&name, found.ok().flatten()),
        Input::Summarised { name, found } => app.summarised(&name, found.ok().flatten()),
        Input::ListMail { name, found, .. } => app.confirm_unsubscribed(&name, found.ok()),
        Input::Addressed {
            message,
            row,
            warning,
            mark,
        } => app.addressed(message, &row, warning.as_deref(), mark),
        Input::Watched { message, warning } => {
            match app.reading.as_mut().map(|reading| &mut reading.shown) {
                Some(shown) if shown.id == message => {
                    shown.asked = warning.as_deref().map(postio_ui::terminal::SafeText::new);
                    vec![Effect::Redraw]
                }
                _ => Vec::new(),
            }
        }
        Input::Body { message, answer } => {
            if app
                .reading
                .as_ref()
                .is_some_and(|reading| reading.shown.id == message)
            {
                app.release_paint();
            }
            app.show(message, answer)
        }
        Input::Earlier { message, found } => app.earlier_read(message, &found),
        Input::Settled { generation } => app.settled(generation),
        Input::Newer(read) => app.newer_read(read),
    };
    effects.extend(app.report_shown());
    effects.extend(app.follow_cursor());
    effects.extend(app.fetches());
    effects.extend(app.filtered_fetches());
    effects.extend(app.hold_paint(&effects));
    effects
}
