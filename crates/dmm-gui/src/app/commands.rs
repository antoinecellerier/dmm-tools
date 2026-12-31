//! The top bar's commands: what the button of each says, and the shortcut
//! that does the same. A button and a key are two ways to one command.

use super::shortcuts::Shortcut;
use super::{App, ConnectionState};
use crate::layout::{AsNode as _, Button, Cx, Node, Said, said};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Command {
    /// Connect, Cancel, Disconnect or Stop retrying: one button, whatever it
    /// says, so that the keyboard's focus stays on it.
    Connection,
    Pause,
    Clear,
}

impl Command {
    fn shortcut(self) -> Shortcut {
        match self {
            Self::Connection => Shortcut::ConnectToggle,
            Self::Pause => Shortcut::TogglePause,
            Self::Clear => Shortcut::ClearSession,
        }
    }
}

impl App {
    pub(super) fn command(&self, cx: &Cx, command: Command) -> Node {
        let button = |paused| self.command_button(cx, command, paused);
        let paused = self.connection.paused;
        match command {
            // As wide as the other word: a press moves nothing.
            Command::Pause => button(paused).with_room_for(button(!paused)),
            _ => button(paused).into(),
        }
    }

    fn command_button(&self, cx: &Cx, command: Command, paused: bool) -> Button {
        let shortcut = command.shortcut();
        let keys = self.keymap.keys(shortcut, cx.ui.ctx(), cx.l10n);
        cx.button(self.command_says(cx, command, paused).keys(&keys))
            .named(command)
            .does_with(move |app, button| app.run_shortcut(&button.ctx, shortcut))
    }

    fn command_says<'a>(&self, cx: &Cx<'a>, command: Command, paused: bool) -> Said<'a> {
        match command {
            Command::Connection => match self.connection.state {
                ConnectionState::Disconnected => said!(cx, "top-bar-connect"),
                ConnectionState::Connecting => said!(cx, "top-bar-cancel"),
                ConnectionState::Connected => said!(cx, "top-bar-disconnect"),
                ConnectionState::Reconnecting => said!(cx, "top-bar-stop-retrying"),
            },
            Command::Pause if paused => said!(cx, "top-bar-resume"),
            Command::Pause => said!(cx, "top-bar-pause"),
            Command::Clear => said!(cx, "top-bar-clear"),
        }
    }
}
