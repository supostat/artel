use tokio::sync::mpsc::UnboundedSender;

use crate::connected_client::ConnectedClient;
use crate::feed_scope::FeedScope;

pub struct Connection {
    lines_to_the_client: UnboundedSender<String>,
    pub client: ConnectedClient,
    pub greeted: bool,
    pub feed_scope: Option<FeedScope>,
}

impl Connection {
    pub fn new(lines_to_the_client: UnboundedSender<String>, client: ConnectedClient) -> Self {
        Self {
            lines_to_the_client,
            client,
            greeted: false,
            feed_scope: None,
        }
    }

    pub fn follows(&self, project: &str) -> bool {
        self.feed_scope
            .as_ref()
            .is_some_and(|feed_scope| feed_scope.covers(project))
    }

    pub fn send_line(&self, line: String) {
        let _client_may_have_left_already = self.lines_to_the_client.send(line);
    }
}
