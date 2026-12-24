use agent_client_protocol::v1::Responder;
use agent_client_protocol::v1::schema::{
    LoadSessionResponse, PromptResponse, RequestPermissionRequest, RequestPermissionResponse,
    SessionNotification, SetSessionModeResponse,
};
use agent_client_protocol::{Error, ErrorCode};
use tokio::sync::mpsc::UnboundedSender;

pub(crate) enum Incoming {
    Update(SessionNotification),
    PermissionRequest {
        request: RequestPermissionRequest,
        responder: Responder<RequestPermissionResponse>,
    },
    SessionLoaded(Result<LoadSessionResponse, Error>),
    ModeSet(Result<SetSessionModeResponse, Error>),
    PromptAnswered(Result<PromptResponse, Error>),
}

impl Incoming {
    pub(crate) fn deliver(self, report: &UnboundedSender<Incoming>) -> Result<(), Error> {
        report.send(self).map_err(|_| {
            Error::new(
                ErrorCode::INTERNAL_ERROR,
                "the session that reads this connection is gone",
            )
        })
    }
}
