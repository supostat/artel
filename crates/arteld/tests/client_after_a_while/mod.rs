use artel_proto::OperatorClient;

use crate::journal_in_the_past::leave_without_the_daemon_for;
use crate::task_client::client_after_a_restart;
use crate::task_stage::TaskStage;

pub async fn client_after_seconds_without_the_daemon(
    stage: &mut TaskStage,
    seconds: i64,
) -> OperatorClient {
    leave_without_the_daemon_for(seconds, stage);
    client_after_a_restart(stage).await
}
