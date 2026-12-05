//! Ordered session shutdown policy, shared by the eventual native UI.
//! The caller owns process handles. This policy never kills by name/PID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action { CloseClient, StopBots, WaitBots, StopServer, WaitServer, StopPortraits, Done }
impl Action {
    fn wire(self) -> &'static str {
        match self {
            Self::CloseClient => "close-client", Self::StopBots => "stop-bots",
            Self::WaitBots => "wait-bots", Self::StopServer => "stop-server",
            Self::WaitServer => "wait-server", Self::StopPortraits => "stop-portraits",
            Self::Done => "done",
        }
    }
}
fn next(client: bool, bots: bool, bots_stopping: bool, server: bool, server_stopping: bool, portraits: bool) -> Action {
    if client { Action::CloseClient }
    else if bots { if bots_stopping { Action::WaitBots } else { Action::StopBots } }
    else if server { if server_stopping { Action::WaitServer } else { Action::StopServer } }
    else if portraits { Action::StopPortraits }
    else { Action::Done }
}

pub(super) fn run(fields: &[std::ffi::OsString]) -> Result<(), String> {
    let [client, bots, bot_stopping, server, server_stopping, portraits] = fields else {
        return Err("Invalid session state".into());
    };
    let f = super::flag;
    println!("{}", next(f(client)?, f(bots)?, f(bot_stopping)?, f(server)?, f(server_stopping)?, f(portraits)?).wire());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhaustive_ordering() {
        for mask in 0..64 {
            let bit = |n| mask & (1 << n) != 0;
            let actual = next(bit(0), bit(1), bit(2), bit(3), bit(4), bit(5));
            if bit(0) { assert_eq!(actual, Action::CloseClient); }
            else if bit(1) { assert_eq!(actual, if bit(2) { Action::WaitBots } else { Action::StopBots }); }
            else if bit(3) { assert_eq!(actual, if bit(4) { Action::WaitServer } else { Action::StopServer }); }
            else if bit(5) { assert_eq!(actual, Action::StopPortraits); }
            else { assert_eq!(actual, Action::Done); }
        }
    }
}
